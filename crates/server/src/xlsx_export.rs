//! Excel workbook serializer for the product export (audit-report hardening, Pass C).
//!
//! See `docs/design/2026-07-27_product-export.md`. This module is the Excel sibling of
//! [`crate::report_export`]'s PDF serializer: [`build_workbook`] is pure aside from the
//! in-memory `rust_xlsxwriter` buffer, unit-tested, and re-derives everything from
//! `last_scan` + the client's POSTed dispositions on every call — nothing is persisted
//! server-side, matching `report_export`'s own contract.
//!
//! # The workbook must never disagree with the PDF
//! Both artifacts are serializers over the SAME `ScanReport` + dispositions + corpus. This
//! module does NOT re-derive classification math independently — it calls the exact same
//! `pub(crate)` helpers `report_export::build_report_json` uses internally (`classify`,
//! `normalize_severity`, `category_for`, `effective_bucket`, `disposition_label`,
//! `client_headline_and_detail`, `resolve_citation`, `resolve_fix`, `effort_hours_bounds`,
//! `finding_key`, `bucket_title`, `provenance_tier_rank`, `Disposition`). A finding's severity,
//! category, matrix bucket, disposition label, citation, and recommended fix are computed
//! identically in both places; only the OUTPUT SHAPE differs. C3-6 (2026-10-01): `bucket` in
//! particular used to be this module's OWN `matrix_bucket(...)` call, with none of
//! `report_export::build_report_json`'s `is_informational`/`is_uncited_ai_finding` gates
//! applied first — a hedged or uncited-AI row could therefore sit in an action tier here while
//! the PDF/JSON correctly held it out, and the three artifacts' bucket counts could disagree.
//! `effective_bucket` (which now folds those two gates in) is the fix: this module calls that
//! one function, never `matrix_bucket` directly. W3 (2026-09-30), extended C4-P2 (2026-10-01):
//! the headline AND detail both go through `client_headline_and_detail` — the SAME
//! plain-language rewrite the PDF uses (preferring a floor rule's authored
//! `finding_headline`/`finding_detail` template, falling back to `defect_headline`/the raw
//! `detail` only when no template is authored) — so the product export (`json/inspection.json` /
//! xlsx) can never leak raw internal gate prose ("Deny…"/"Require…") that the PDF has already
//! rewritten. Before C4-P2, only the headline went through the rewrite; `FindingRow::detail`
//! took the raw `finding.detail` unconditionally, so a floor rule with an authored
//! `finding_detail` template rewrote cleanly in the PDF's `CuratedSiteJson::detail` while
//! `json/inspection.json`/the workbook still printed the gate's own enforcement prose for the exact
//! same finding. `FindingRow::detail` is NOT an internal-completeness field — the raw
//! `finding.detail` lives only on `Finding` itself (never re-exported verbatim here).
//!
//! C4-P2 also extends this module's citation/category/confidence computation to call
//! `citation_for_finding`/`category_for_finding`/`hedge_confidence` (not the plain
//! `resolve_citation`/`category_for`/a bare `finding.confidence` read) — see those functions'
//! doc comments for the AI-tier citation/category/hedge-consistency bugs this closes.
//!
//! # Why this is fed from `ScanReport`, not `AuditReportJson`
//! `AuditReportJson` already excludes false positives, caps snippets/what's-healthy, and
//! partitions dependency findings into a separate lane — exactly the curation the PDF wants.
//! The workbook's whole point is the UNCUT dataset (false positives get their own sheet with
//! reasons, snippets are capped only defensively against Excel's cell limit, every audited
//! rule appears in Coverage regardless of cap). So [`build_workbook`] runs its OWN partition
//! pass over `report.findings`, reusing only the low-level pure functions above — never the
//! already-curated `AuditReportJson` type.
//!
//! # Pass 3 — the workbook is partitioned by KIND, not flattened onto one sheet
//! The workbook was designed on a BINARY premise: a row is a violation or it is not. An
//! inspection now returns five kinds of statement with genuinely different payloads
//! ([`camerata_api_types::audit::FindingKind`]), and W3 carried them here by appending a
//! single `Kind` column to the one findings sheet — a correct minimal carry, explicitly
//! deferring the redesign to Pass 3. This is that redesign, and its rule is: a row renders
//! where ITS OWN columns mean something, and in exactly one place.
//!
//! | Kind | Sheet | Why there |
//! |---|---|---|
//! | `Defect`, `Deviation`, absent kind | **All Findings** (+ per-area views) | something is wrong at a site. An ABSENT kind lands here deliberately: an unmapped emission path must surface among the accusing rows, never be filed into an informational tab. |
//! | `Deviation` (again, per RULE) | **Deviations** | the deviation payload is GROUP-level by construction (`deviating_sites` / `assessed_sites` repeat verbatim on every row of the rule). One row per rule states "N of M sites deviate from <convention>" from columns, instead of repeating the same two numbers down N rows. NOT a filtered duplicate of All Findings — a different grain. |
//! | `ConventionObserved`, `NoConvention` | **Conventions** | nothing is wrong at a site. This is the derived decision set (A5.5) that becomes the client's `AGENTS.md`, so it is a shipped deliverable, not filler. |
//! | `NotAssessed` | **Coverage** | "armed but not evaluable" is a coverage disclosure, not a finding. It gets honest billing next to the tool-coverage gaps and the never-run rules, not equal billing with defects. |
//!
//! Row conservation across that partition is a test, not a hope:
//! `req_pass3_every_exported_row_lands_on_exactly_one_sheet`. It is also what keeps the
//! self-measurement parity harness honest — that harness requires every `json/inspection.json` row's
//! headline to appear verbatim somewhere in the workbook, so a kind whose sheet forgot to
//! render a headline column would be a PARITY FAULT, by name.

use camerata_api_types::package_paths::{
    csv_path, json_path, ALL_FINDINGS_JSON, DS_CONVENTIONS, DS_COVERAGE, DS_DEPENDENCIES,
    DS_DEVIATIONS, DS_FALSE_POSITIVES, DS_NOT_ASSESSED, DS_RULES_APPLIED, JSON_DIR,
};
use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::Context;
use camerata_api_types::audit::{FindingKind, NotAssessedReason};
use rust_xlsxwriter::{Color, Format, FormatAlign, Workbook, Worksheet, XlsxError};
use serde::Serialize;

use crate::dep_audit::DEP_AUDIT_RULE_ID;
use crate::onboard::ScanReport;
use crate::release_gate::side_by_side::{side_by_side, Work};
use crate::report_export::{
    category_for_finding, citation_for_finding, classify, client_headline_and_detail,
    effort_hours_bounds, finding_key, hedge_confidence, is_hedged, normalize_severity,
    provenance_tier_rank, resolve_citation, resolve_effort, sanitize_report_findings,
    title_for_finding, Disposition, ReportOptions, ReviewedReport,
};
use crate::report_export::{ToolNote, ToolNoteKind};

// ── Row model (the intermediate shape shared by every findings-style sheet) ────────

/// A row's `disposition_kind` in the files for tools: the decision by its name, or the words for a
/// row nobody decided, which differ for one the reviewer edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(untagged)]
enum DispositionInFiles {
    Kind(Disposition),
    Words(&'static str),
}

impl DispositionInFiles {
    fn of(kind: Option<Disposition>, label: &str) -> Option<Self> {
        kind.map(|kind| {
            if kind == Disposition::Unresolved && vocabulary::is_edited_not_decided(label) {
                Self::Words(vocabulary::EDITED_NOT_DECIDED)
            } else {
                Self::Kind(kind)
            }
        })
    }
}

/// A source that was collapsed into a row ([`crate::review_tree::FlaggedBy`]), as the files carry
/// it. It is named by its [`crate::report_export::site_id`], as every row is: the key itself holds
/// our own name of the repository and is never printed.
#[derive(Debug, Clone, Serialize)]
struct CollapsedSource {
    rule_id: String,
    tool: Option<String>,
    site_id: String,
    path: String,
    line: usize,
}

impl CollapsedSource {
    fn of(source: &crate::review_tree::FlaggedBy) -> Self {
        Self {
            rule_id: source.rule_id.clone(),
            tool: source.tool.clone(),
            site_id: crate::report_export::site_id(&source.site_key),
            path: source.path.clone(),
            line: source.line,
        }
    }
}

/// One row of the "All Findings" / per-category / "False Positives" sheets — the ~21-column
/// spec from the design doc, PLUS the Fix-specific and Recommended-Fix columns (approved
/// additions). Computed
/// once per non-dependency [`crate::onboard::Finding`] in [`partition_rows`], then written
/// verbatim by every sheet writer (never re-derived per sheet).
///
/// `Serialize`: this is ALSO the row shape `json/inspection.json` (the product export's
/// machine-readable sibling of the workbook, see [`build_findings_export`]) serializes
/// verbatim — the exact same struct, not a parallel DTO, so the JSON and the xlsx can never
/// disagree on a field. Field names are the stable wire contract for `json/inspection.json`; treat
/// a rename here as a breaking change for anything that parses that file.
#[derive(Serialize)]
pub struct FindingRow {
    severity: String,
    headline: String,
    /// The rule's plain title (or the AI-tier title), for the workbook's Rule columns. Not
    /// exported: `json/inspection.json` and the datasets keep their field set.
    #[serde(skip)]
    rule_title: String,
    repo: String,
    path: String,
    line: usize,
    rule_id: String,
    /// #616 and #696: the library rule this row's finder-named rule id was fitted to, empty for
    /// every other row (and so absent from the file). The row keeps its own `rule_id`; every
    /// surface that names or counts a row's rule (the Rules columns, a Fix's rules, its ticket,
    /// the rules with problems and the release gate's recount of them) reads
    /// [`Self::counted_rule_id`], so a fitted row counts under its library rule everywhere.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    fitted_rule_id: String,
    /// Of a convention: how many places depart from it, each a row of its own. Not exported: the
    /// row's text says it.
    #[serde(skip)]
    places_departing: usize,
    /// The package of a dependency advisory row (empty for any other row): part of the place key.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    place_subject: String,
    category: String,
    /// `"do_now"` | `"do_next"` | `"plan"` | `"accepted"` | `"informational"` | `"held"` (C5-4;
    /// matches [`effective_bucket`] — C3-6), or empty for a false-positive row (a FP has no
    /// matrix cell — it is excluded from the matrix entirely, same as the PDF).
    /// `"informational"` is the severity-capped (≤ medium) conventions-to-consider appendix;
    /// `"held"` is a calibration hedge at ANY severity (C5-4). Both are held-for-review
    /// destinations the PDF/JSON route a hedged or uncited-AI finding to, never an action tier —
    /// see the Index sheet's disposition summary line.
    bucket: &'static str,
    /// The classified [`Disposition`] this session, or `None` for a false-positive row
    /// (`classify` must never be called on an FP-dispositioned finding — see
    /// `report_export::classify`'s doc comment). Drives the Index sheet's disposition
    /// summary line and each category sheet's tab color / worst-open-severity ranking. The files
    /// for tools carry it as [`Self::disposition_in_files`].
    #[serde(skip)]
    disposition_kind: Option<Disposition>,
    #[serde(rename = "disposition_kind")]
    disposition_in_files: Option<DispositionInFiles>,
    disposition_label: String,
    effort: String,
    /// The estimate of the FIX the row belongs to, the same words at each of its places
    /// ([`crate::report_export::estimate`]); of the row alone when it has no Fix.
    est_hours: String,
    /// What the row is ordered by in the plan ([`crate::report_export::urgency`]).
    #[serde(skip)]
    urgency: crate::report_export::urgency::Urgency,
    /// C4-P2: the CANONICAL confidence (`report_export::hedge_confidence`), not a raw read of
    /// `Finding::confidence` — `"needs-review"` whenever `needs_review` below is `true`, and
    /// never otherwise (a strict biconditional, enforced at the one point both fields are set).
    confidence: String,
    /// C4-P2 / C5-4: the CANONICAL hedge flag (`report_export::is_hedged`) — `true` whenever
    /// this row's own calibration confidence says `"needs-review"` OR `bucket` above is
    /// `"informational"` or `"held"` (being held for review is itself a hedge, regardless of
    /// which signal routed it there).
    needs_review: bool,
    /// The concrete reason a row waits for a reviewer ([`crate::report_export::waiting_reason`]),
    /// the same words the PDF prints. Read by the "Why it is waiting" column; not exported to
    /// `json/inspection.json`, which keeps its field set.
    #[serde(skip)]
    why_waiting: Option<String>,
    in_test: bool,
    /// `"Deterministic"` | `"Preview: {tool}"` | `"AI-advisory"` | `"Reviewer"`: who found the
    /// row, from the row and the run ledger (`report_export::how_checked`).
    provenance: String,
    /// What the outside tool that found this row said about its own automatic fix, read from
    /// the stored finding ([`crate::onboard::Finding::tool_fixable`]). Internal: the Task rule
    /// reads it ([`subgroups::SiteFact::tool_fixable`]); the wire keeps its field set.
    #[serde(skip)]
    tool_fixable: Option<bool>,
    /// C3-6: the RAW citation kind (`"grounded"` | `"related"` | `"preview"` | `"advisory"`)
    /// behind `provenance`'s display label above — never serialized (the label is the wire value for
    /// `json/inspection.json`); kept only so the row sort below can call the SAME
    /// `report_export::provenance_tier_rank` the within-bucket matrix ordering uses, rather
    /// than re-deriving a rank from the formatted label string.
    #[serde(skip)]
    citation_kind: String,
    citation_label: String,
    /// Newline-separated citation source URLs (plain text, not hyperlink objects — a cell
    /// can carry several URLs).
    citation_urls: String,
    /// #488: the framework items the row's rule maps to ([`crate::framework_refs`]), read from
    /// the inspection's rule snapshot under [`Self::counted_rule_id`]. `None`, and so absent from
    /// every file, when no row of the package has a reference (the package-wide switch in
    /// [`partition_rows_for`]); otherwise on every row, empty for an unmapped one.
    #[serde(skip_serializing_if = "Option::is_none")]
    framework_references: Option<Vec<crate::framework_refs::FrameworkReference>>,
    /// C4-P4 (residual defect 2): human-readable rule TITLES (never raw rule ids) — see
    /// `report_export::also_matches_titles`'s doc comment. This is ALSO the `json/inspection.json`
    /// "also_matches" field (this struct serializes verbatim), so the raw-id leak closed in the
    /// PDF's "Also violates" line had a second, independent instance right here.
    /// D2: on a row that carries other rows at its place (`facts.carried_by` of those rows names
    /// it) the ids of the rules it carries are listed here after any rule titles above, so the
    /// machine file says which rules the place also matches. The workbook shows the titles of
    /// [`Self::also_legacy`] and lists every rule of a place on All problems.
    also_matches: String,
    /// The rule titles of [`Self::also_matches`] before D2: rules demoted into this row by a
    /// merge. What the workbook's Rules cell reads. Not exported.
    #[serde(skip)]
    also_legacy: String,
    /// The rule ids behind [`Self::also_legacy`]: rules that flagged the same place and were
    /// kept as demotions of this row. A Fix lists them as rules of its own.
    #[serde(skip)]
    also_match_ids: Vec<String>,
    /// The rule ids of the rules folded into this row under a rule of their own whose standard fix
    /// text the row's `fix` carries (#586). The release check reads this, not the prose. Absent
    /// when the row has none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    fix_merged_rules: Vec<String>,
    status: String,
    snippet: String,
    detail: String,
    /// Why the problem matters to the client's business, from the finder's `business` (empty for
    /// a row with none). Cleaned for the client. Workbook only: `json/inspection.json` keeps its fields.
    #[serde(skip)]
    why_business: String,
    /// Why the problem matters technically, the finder's `why` on its own (empty for a row with
    /// none). Workbook only, like [`Self::why_business`].
    #[serde(skip)]
    why_technical: String,
    /// **P2 (2026-09-29): the PRIMARY fix, shown FIRST** — a codebase-specific remediation
    /// for THIS finding, generated at scan time by
    /// [`crate::ai_audit::generate_fix_specifics`] (see `report_export::CuratedSiteJson::
    /// fix_for_this_finding`'s doc comment, which this field mirrors verbatim). `None` when
    /// fix-generation never ran (a deterministic-only scan) or gave up after retries — the
    /// latter is a pipeline gap only (C3-1b), never a hedge; the `fix` column below still
    /// carries the rule's authored remediation in that case.
    fix_specific: Option<String>,
    /// `fix_specific` with its code-span backticks intact (not in the wire contract): the PDF
    /// sets the code runs from it. Skipped on serialization.
    #[serde(skip)]
    fix_specific_raw: Option<String>,
    /// `fix` with its code-span backticks intact (not in the wire contract). Skipped.
    #[serde(skip)]
    fix_raw: Option<String>,
    /// The two fixes of a row whose heading may be about another rule than its own, as (rule,
    /// text) with the code-span backticks intact, the row's own first (#1772). Empty for every
    /// other row. Skipped: `fix_specific` and `fix` carry both.
    #[serde(skip)]
    fixes_in_doubt: Vec<(String, String)>,
    /// The rule's AUTHORED, client-facing remediation text (see [`crate::report_export::resolve_fix_for_row_chosen`]), with this
    /// finding's placeholder tokens already substituted — SECONDARY context now that
    /// `fix_specific` above is the primary fix. `None` — rendered as a blank cell / JSON
    /// `null`, never fabricated and never `directive` — when the rule's default option has no
    /// authored `remediation` yet.
    fix: Option<String>,
    /// D8: `"Tailored fix"` (written for this code, passed the checks), `"Standard fix"` (the
    /// rule's own guidance) or empty (the row carries no fix text). Neutral client wording; one
    /// definition, [`crate::report_export::fix_type_label`].
    fix_type: String,
    is_fp: bool,
    /// The auditor's FP reason as a client file prints it
    /// ([`crate::report_export::client_reason`]), populated only when `is_fp`.
    fp_reason: String,
    /// M4: the review flags the engine left on the row, comma separated. Written ONLY to the
    /// "Review flags" column of an INTERNAL workbook (A2b: engine notes are never client output),
    /// so it is not serialized into `json/inspection.json` or any dataset.
    #[serde(skip)]
    review_flags: String,
    /// M4: why the row is held for a reviewer's decision (evidence not found, junk text), or
    /// empty. Internal workbook only, like [`Self::review_flags`]: an internal export may carry
    /// held rows, each marked here.
    #[serde(skip)]
    held: String,
    /// Pass-1 W7 (C5): every evidence site a merge ABSORBED into this row
    /// (`Finding::also_locations`, verbatim). Before W7 this field reached NO artifact, so a
    /// row representing three detected sites exported as one line at one `path:line` — an
    /// over-merge was observationally identical to a detection miss (tracker C5: the client
    /// was told there is one site; there were three; the other two reached no artifact).
    /// Serialized into `json/inspection.json` and rendered in the workbook's "Also found at"
    /// column, so every absorbed site is observable in the detail artifacts.
    also_locations: Vec<crate::onboard::MergedLocation>,
    /// Every source that was collapsed into this row because it was mechanically the same site
    /// (`Finding::flagged_by`), each with its OWN path and line (amendment A1): a collapse never
    /// loses a location. Serialized into `json/inspection.json` and listed in the workbook's "Also found
    /// at" column when the source cited another line.
    flagged_by: Vec<CollapsedSource>,
    /// The library rule each made-up id merged into this row (an absorbed site, a collapsed
    /// source or a demoted match) was fitted to, by made-up id (#742). Such a place counts under
    /// the library rule, as the made-up id's own rows do. Not exported: `json/inspection.json`
    /// keeps the ids as they were flagged.
    #[serde(skip)]
    absorbed_fits: std::collections::BTreeMap<String, String>,
    /// Where the row is and what became of it, for [`crate::review_tree::place_list`]. Not
    /// exported: `site_count` is its length.
    #[serde(skip)]
    places: crate::review_tree::RowPlaces,
    /// The places a departure stands for beyond those it names ("6 more places"). Not exported.
    #[serde(skip)]
    more_places: usize,
    /// Pass-1 W7 (C5): the total number of distinct evidence sites this row represents —
    /// its own `path:line` plus every absorbed `also_locations` entry. `1` for an un-merged
    /// row. The single number that makes "one row, N sites" impossible to misread as "one
    /// row, one site".
    site_count: usize,
    /// Pass-1 W3 (A5.6): what this row IS — flattened
    /// [`camerata_api_types::audit::KindOnWire`], so `json/inspection.json` (which serializes this
    /// struct verbatim) carries a flat `"kind"` discriminator plus the variant's payload
    /// fields (a Deviation's numerator/denominator/convention) on EVERY row; an absent kind
    /// renders the explicit `"unspecified"` tag, never a silent `"defect"`. The grader reads
    /// json/inspection.json — a kind that reached only the PDF would be the exact B2 defect class
    /// that produced the hearth 0/12 result.
    #[serde(flatten)]
    kind: camerata_api_types::audit::KindOnWire,
    /// M2/M8: what moved this row's severity and why, as finished sentences (for example
    /// "Severity lowered from high to info: no file or line was identified for this
    /// finding."). Empty when nothing moved it. Always present, so every row carries the same
    /// keys.
    severity_adjustments: String,
    /// H11: the commit of the earlier inspection this row was carried forward from, when this
    /// run re-audited only the changed files. Empty when the row was found this run.
    carried_from: String,
    /// True when the reviewer edited any field of this row (WO8, design 5.1). Present on every
    /// row of every export, so a reader can tell the engine's text from the reviewer's.
    reviewer_edited: bool,
    /// The ids of the edits applied to this row, in the order they were applied. Empty when
    /// `reviewer_edited` is false. The reviewer's reasons and name never appear in an export.
    edit_ids: Vec<String>,
    /// True when the project has more than one repo, so every site this row prints names its
    /// repo (`src/index.ts:12` is a different place in each service). Not serialized: the
    /// row's own `repo` field already says which service it is.
    #[serde(skip)]
    multi_repo: bool,
    /// For a leaked credential that another repo of the project also flags under the same name:
    /// a finished note naming those repos. Display only: the rows stay separate and each is
    /// counted. Absent for every other row.
    #[serde(skip_serializing_if = "String::is_empty")]
    same_credential_note: String,
    /// The server's side of a call that does not agree with it (#1776), shown and never counted.
    #[serde(skip_serializing_if = "Option::is_none")]
    compared_with: Option<camerata_api_types::app_server::ComparedWith>,
    /// What to check before the row's severity is settled, while nobody has. Absent for every other
    /// row, so a package without an open check has no such key.
    #[serde(skip_serializing_if = "Option::is_none")]
    check: Option<crate::report_export::checks::CheckInFiles>,
    /// How closely the row was reviewed and where it sits in the review tree (design 3B and A5).
    /// On every row of every export.
    #[serde(flatten)]
    facts: crate::report_export::RowFacts,
    /// Why the row was escalated, in the closed reason vocabulary, on an INTERNAL package's data
    /// files only (`json/inspection.json`, `json/` and `csv/`). Empty, and so absent from the file, for a
    /// row that was not escalated and for every row of a client package: no client file carries
    /// the key. No rank, outlier mark, disagreement or model text is ever serialized.
    #[serde(skip_serializing_if = "String::is_empty")]
    escalation_reason: String,
    /// The group reviewer's triage of the row, for the INTERNAL workbook's columns only. It is
    /// never serialized: the one thing of it a data file carries is [`Self::escalation_reason`],
    /// and a client workbook has no such column.
    #[serde(skip)]
    internal_triage: Option<crate::report_export::InternalTriage>,
    /// The engine's own reasons to doubt the row ([`crate::possible_false_positive`]), on an
    /// INTERNAL package only: its workbook's technical band and its data files. `None`, and so
    /// absent from the file, for a row with no reason and for every row of a client package: no
    /// client file carries the key. The flag never changes any other field of the row.
    #[serde(skip_serializing_if = "Option::is_none")]
    possible_false_positive: Option<crate::possible_false_positive::PossibleFalsePositive>,
    /// The Fix ids of the other causes with a row at the same place as this row
    /// ([`crate::possible_duplicate`]), on an INTERNAL package only, like
    /// [`Self::possible_false_positive`]: absent for a row with none and for every row of a client
    /// package. The hint never changes any other field of the row.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    possible_duplicate_of: Vec<String>,
    /// The same causes by name with the id beside it, for the workbook's cell. Not in the data
    /// file, whose field holds the ids alone for a program to match.
    #[serde(skip)]
    possible_duplicate_names: Vec<String>,
}

/// One row of the `Dependencies` sheet — the `DEP_AUDIT_RULE_ID` carve-out, same as the
/// PDF's own dependency-snapshot section.
#[derive(Clone, Serialize)]
struct DepRow {
    package: String,
    /// The manifest or lockfile the advisory was found in.
    path: String,
    /// How closely the row was reviewed and where it sits in the review tree.
    #[serde(flatten)]
    facts: crate::report_export::RowFacts,
    /// True when the reviewer edited any field of this advisory's row, and the ids of their edits.
    reviewer_edited: bool,
    edit_ids: Vec<String>,
    advisory: String,
    severity: String,
    repo: String,
    /// W33: the patched version OSV reports, if any. `None` ⇒ no fix is available yet.
    fixed_version: Option<String>,
    /// Whether a patched version exists and is not known, as in an inspection saved by an earlier
    /// build. The Fixed in column then sends the reader to the advisory, as `action` does in the
    /// machine files.
    #[serde(skip)]
    fixed_unknown: bool,
    /// W33 ownership tag: `client_owned` when a patch exists (upgrade is the fix) or
    /// `external_dependency` when none does (not-yet-fixable — the "outside your control" class).
    ownership: String,
    /// What the client does when it is not the plain package upgrade: the realistic action when
    /// the CVE is not yet fixable (W33), the parent upgrade when the package comes in through a
    /// parent (#643, `dep_upgrade_groups::parent_upgrade`), or the override when no direct
    /// dependency reaches it (#828, `dep_upgrade_groups::override_upgrade`). Empty for a direct
    /// upgrade, which the sheet states from `fixed_version`.
    action: String,
    /// The engine's status word for the row, the one the All problems rows carry as `status`
    /// (`carried-baseline` or `waived-inline` for a suppressed row). Left out while the row is
    /// active, so an export written before the field has the same shape.
    #[serde(default, skip_serializing_if = "status_is_active")]
    status: String,
    /// What the reviewer decided about the advisory and the words for it (#1691), as the All
    /// problems rows carry them. Left out while nobody has decided, like `status`.
    #[serde(skip)]
    disposition_kind: Option<Disposition>,
    #[serde(rename = "disposition_kind", skip_serializing_if = "Option::is_none")]
    disposition_in_files: Option<DispositionInFiles>,
    #[serde(skip_serializing_if = "String::is_empty")]
    disposition_label: String,
    /// The advisory's id (`GHSA-...`), to count an advisory found in two lockfiles once. Not
    /// exported: the Dependencies sheet has one row for each advisory in each lockfile.
    #[serde(skip)]
    advisory_id: String,
    /// The parent upgrade of a package that comes in through a parent (#643); `None` for any other
    /// row. Not exported: `action` carries its sentence.
    #[serde(skip)]
    parent_upgrade: Option<crate::dep_upgrade_groups::ParentUpgrade>,
    /// The override of a package no direct dependency reaches (#828); `None` for any other row.
    /// Not exported: `action` carries its sentence.
    #[serde(skip)]
    override_upgrade: Option<crate::dep_upgrade_groups::OverrideUpgrade>,
    /// The package's scope: `production`, `development` or `unknown`, read from the row's
    /// `dep_scope` capture. Always present.
    scope: String,
    /// Why the row's severity moved, as finished sentences; empty when nothing moved it. Always
    /// present.
    severity_adjustments: String,
    /// The row's facts for the versions its Fix states (#1609). Not exported: the Fix carries them.
    #[serde(skip)]
    upgrade_row: Option<crate::dep_upgrade_groups::UpgradeRow>,
    /// As on [`FindingRow::places`]: the package in its lockfile. Not exported.
    #[serde(skip)]
    places: crate::review_tree::RowPlaces,
}

fn status_is_active(status: &String) -> bool {
    status.is_empty() || status == crate::finding_status::ACTIVE
}

/// One row of the `Coverage` sheet: an audited rule id, uncapped (the PDF's what's-healthy
/// section caps at 10; the workbook doesn't need to).
#[derive(Serialize)]
struct CoverageRow {
    rule_id: String,
    title: String,
    category: String,
    citation_kind: String,
    citation_label: String,
    findings_count: usize,
    /// What the ledger says of the rule (`found`, `clean`, `not_shown_clean`, `partly_checked`,
    /// `not_checked` or `nothing_to_check`): a count of 0 alone does not say whether the rule was
    /// clean or never ran.
    #[serde(serialize_with = "result_word")]
    result: crate::report_export::rule_results::RuleResult,
    /// The rule did not run on everything it applies to. True beside `found` too: a problem in
    /// one service says nothing of the service the rule did not run on.
    not_fully_checked: bool,
    /// What checked the rule in this inspection, in the words of the Rules checked sheet.
    how_checked: String,
    /// For a project of several repos: what the rule found in each service, so "clean" is never
    /// said of the project when it holds for only some of the services. Empty for one repo.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    by_repo: Vec<CoverageRepoCell>,
    /// With one repo and nothing to report: why the rule is not counted as clean. With several,
    /// the repo's own line says it.
    #[serde(skip)]
    why_not_clean: Option<String>,
}

fn result_word<S: serde::Serializer>(
    result: &crate::report_export::rule_results::RuleResult,
    s: S,
) -> Result<S::Ok, S::Error> {
    s.serialize_str(result.word())
}

/// One service's result for a rule on the Coverage sheet: the ledger's cell state for it,
/// finished as the same label the patterns section prints.
#[derive(Serialize)]
struct CoverageRepoCell {
    repo: String,
    result: String,
}

/// One row of the Coverage sheet's "Rules applied" appendix (P7 — evidence-based alternative
/// selection): a client-visible audit trail of every multi-option rule this scan decided an
/// alternative for, so a WRONG pick costs a glance at this table rather than a false finding
/// buried in the report. Built from `ScanReport::recommendations` — see
/// [`build_rules_applied_rows`].
#[derive(Serialize)]
struct RulesAppliedRow {
    /// The service this pick was made for, set only when the project has several repos: each
    /// service is assessed on its own and its pick is not another's.
    #[serde(skip_serializing_if = "String::is_empty")]
    repo: String,
    rule_id: String,
    /// The human label of the chosen option (resolved against the corpus when available,
    /// else the bare option id) — or an explicit "Not applicable" note when the rule's
    /// concern was judged not to apply to this codebase at all (P7: `applicable == false`),
    /// in which case NO option was actually checked against.
    chosen: String,
    /// The `file:line` evidence backing the pick, or a blank cell when none was recorded
    /// (an operator-forced pick, a not-applicable rule, or a pre-P7 recommendation).
    evidence: String,
    applicable: bool,
}

/// Build the Coverage sheet's "Rules applied" appendix rows from every recommendation this
/// scan recorded (`ScanReport::recommendations` — one entry per multi-option rule the audit
/// decided an alternative for). Sorted by rule id for a deterministic, diffable sheet.
fn build_rules_applied_rows(
    report: &ScanReport,
    corpus: Option<&camerata_rules::RuleSet>,
) -> Vec<RulesAppliedRow> {
    // One pick per rule and service when the project has several repos; the by-rule map keeps
    // only the last service's pick and would state it for all of them.
    let multi = report.repos.len() > 1 && !report.recommendations_by_repo.is_empty();
    let picks: Vec<&crate::ai_audit::RuleRecommendation> = if multi {
        report.recommendations_by_repo.iter().collect()
    } else {
        report.recommendations.values().collect()
    };
    let mut rows: Vec<RulesAppliedRow> = picks
        .into_iter()
        .map(|rec| {
            let chosen = if !rec.applicable {
                "Not applicable, no evidence this concern applies here".to_string()
            } else {
                corpus
                    .and_then(|c| c.get_by_id(&rec.rule_id))
                    .and_then(|r| {
                        r.options
                            .iter()
                            .find(|o| o.id == rec.recommended_option_id)
                            .map(|o| o.label.clone())
                    })
                    .unwrap_or_else(|| rec.recommended_option_id.clone())
            };
            RulesAppliedRow {
                repo: if multi {
                    rec.repo.clone()
                } else {
                    String::new()
                },
                rule_id: rec.rule_id.clone(),
                chosen,
                evidence: rec.evidence.clone().unwrap_or_default(),
                applicable: rec.applicable,
            }
        })
        .collect();
    rows.sort_by(|a, b| (&a.rule_id, &a.repo).cmp(&(&b.rule_id, &b.repo)));
    rows
}

// ── Partition (mirrors `build_report_json`'s partition loop, sharing its primitives) ──

/// Partition `report.findings` into per-finding rows (everything except the dependency
/// carve-out) + dependency rows, reusing the exact same classification/citation/fix helpers
/// `report_export::build_report_json` calls. False positives are KEPT here (with their
/// reason) rather than dropped — the workbook's False Positives sheet is where they surface.
///
/// Rows are returned PRE-SORTED (severity desc, then provenance tier, then repo/path/line —
/// C3-6 added the provenance tie-break so a security/deterministic finding sorts ahead of an
/// architecture/advisory one of the same severity, matching the within-bucket order
/// `report_export::build_report_json`'s matrix now uses) — the one true sort order both
/// `build_workbook` and `build_findings_export` (`json/inspection.json`) consume as-is, rather than
/// each sorting its own copy and risking two orderings silently drifting apart.
#[cfg(test)]
fn partition_rows(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    chosen_options: &HashMap<String, String>,
) -> (Vec<FindingRow>, Vec<DepRow>) {
    partition_rows_for(reviewed, corpus, chosen_options, false)
}

/// `f` as [`crate::review_tree::place_list`] reads it. A suppressed advisory is accepted whatever
/// its decision says; a suppressed problem follows its disposition, which already reads the status.
fn row_places(
    f: &crate::onboard::Finding,
    ruled_out: bool,
    disposition: Option<Disposition>,
) -> crate::review_tree::RowPlaces {
    use crate::review_tree::Standing;
    let suppressed =
        f.rule_id == DEP_AUDIT_RULE_ID && crate::finding_status::is_suppressed(&f.status);
    crate::review_tree::RowPlaces {
        at: f.places(),
        standing: if f.kind.as_ref().is_some_and(FindingKind::is_informational) {
            Standing::NoProblem
        } else if ruled_out {
            Standing::RuledOut
        } else if suppressed || disposition.is_some_and(Disposition::is_accepted) {
            Standing::Accepted
        } else if crate::review_tree::questions::is_question(&f.rule_id)
            && disposition.is_some_and(|d| crate::report_export::is_held_for_review(f, d))
        {
            Standing::Question
        } else {
            Standing::ToDo
        },
    }
}

/// [`partition_rows`] for a client package (`internal` false) or the operator's own (`internal`
/// true, which adds the group reviewer's triage columns to every row).
fn partition_rows_for(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    chosen_options: &HashMap<String, String>,
    internal: bool,
) -> (Vec<FindingRow>, Vec<DepRow>) {
    let report: &ScanReport = reviewed.report();
    let dispositions = reviewed.dispositions();
    let facts_index = crate::report_export::RowFactsIndex::new(reviewed);
    // C4-R3: same zero-width/BOM sanitization `build_report_json` applies to the PDF's JSON —
    // see `sanitize_report_findings`'s doc comment for why this is the one shared ingestion
    // point rather than a per-artifact patch.
    let mut report = sanitize_report_findings(report);
    // #1772: the fix of a row answers its heading, as in the PDF's data.
    crate::report_export::heading_fix::answer_the_headings(
        &mut report,
        |f| crate::report_export::ruled_out(dispositions, f),
        corpus,
        chosen_options,
    );
    let report = &report;
    let ways_checked = crate::report_export::how_checked::ways_checked(report);
    // The engine's reasons to doubt each row: the operator's review aid, on an internal package
    // only. Worked out by the one function the review view also calls.
    let fp_index = internal.then(|| crate::possible_false_positive::FpIndex::new(&report.findings));
    let dup_index = internal.then(|| {
        crate::possible_duplicate::DupIndex::new(
            report.tree.as_ref(),
            &report.findings,
            report.ledger.duplicate_checks(),
        )
    });
    let group_labels: std::collections::HashMap<&str, &str> = report
        .tree
        .iter()
        .filter(|_| internal)
        .flat_map(|t| &t.nodes)
        .map(|n| (n.id.as_str(), n.label.as_str()))
        .collect();
    let row_of: std::collections::HashMap<&str, &crate::onboard::Finding> = report
        .findings
        .iter()
        .filter(|_| internal)
        .map(|f| (f.site_key.as_str(), f))
        .collect();
    // The run's rule fits, so a made-up id merged into another row counts under its library
    // rule (#742).
    let fits = crate::rule_fit::fits_of(report.ledger.rule_fit());
    let mut rows = Vec::new();
    let mut dep_rows = Vec::new();
    // The repos that flag a credential under the same name, for the display-only note on each
    // such row. Nothing to link in a project of one repo.
    let credentials = if report.repos.len() > 1 {
        crate::onboard::credential_cross_ref::CredentialIndex::new(&report.findings)
    } else {
        crate::onboard::credential_cross_ref::CredentialIndex::default()
    };

    // The package upgrade each advisory row asks for: one version for all advisories of a package.
    let versions_for_all =
        crate::dep_upgrade_groups::upgrade_version_of_rows(report.findings.iter().filter(|f| {
            dispositions.get(&finding_key(f)).map(|d| d.state.as_str()) != Some("FalsePositive")
        }));
    for f in &report.findings {
        let wire = dispositions.get(&finding_key(f));
        let is_fp = wire.map(|d| d.state.as_str()) == Some("FalsePositive");
        // A ruled-out advisory is a row of the Ruled out sheet like any other ruled-out row. Kept
        // here it stayed on Dependencies as open, which the PDF contradicted.
        if f.rule_id == DEP_AUDIT_RULE_ID && !is_fp {
            let ownership = crate::ownership::ownership_of(&f.rule_id, &f.captures);
            let parent_upgrade = crate::dep_upgrade_groups::ParentUpgrade::of(f);
            let override_upgrade = crate::dep_upgrade_groups::OverrideUpgrade::of(f);
            let action = match crate::ownership::ownership_action(ownership) {
                Some(a) => a.to_string(),
                None => crate::dep_upgrade_groups::row_action_text(f)
                    .or_else(|| {
                        versions_for_all
                            .get(&f.site_key)
                            .map(|v| format!("Upgrade to >= {v}."))
                    })
                    .unwrap_or_default(),
            };
            let (disposition_kind, disposition_label) =
                crate::report_export::advisory_decision(f, wire).unzip();
            let mut upgrade_row = crate::dep_upgrade_groups::UpgradeRow::of(f);
            if let (Some(row), Some(Disposition::Ignored)) = (&mut upgrade_row, disposition_kind) {
                row.accept();
            }
            dep_rows.push(DepRow {
                places: row_places(f, false, disposition_kind),
                package: f.snippet.clone(),
                path: f.path.clone(),
                facts: facts_index.facts(f),
                reviewer_edited: crate::report_export::is_reviewer_edited(f),
                edit_ids: crate::report_export::edit_ids_of(f),
                advisory: f.detail.clone(),
                severity: normalize_severity(&f.severity),
                repo: f.repo.clone(),
                fixed_version: crate::dep_audit::fixed_version::stated_version(f),
                fixed_unknown: crate::dep_audit::fixed_version::stated(f)
                    == crate::dep_audit::fixed_version::FixedVersion::Unknown,
                ownership: ownership.tag().to_string(),
                action,
                status: f.status.clone(),
                disposition_kind,
                disposition_in_files: DispositionInFiles::of(
                    disposition_kind,
                    disposition_label.as_deref().unwrap_or_default(),
                ),
                disposition_label: disposition_label.unwrap_or_default(),
                advisory_id: crate::dep_upgrade_groups::advisory_id(f),
                parent_upgrade,
                override_upgrade,
                scope: crate::dep_scope::scope_of_capture(f).word().to_string(),
                severity_adjustments: crate::severity_bounds::severity_adjustment_lines(f, corpus)
                    .join(" "),
                upgrade_row,
            });
            continue;
        }

        // E2 / W8 (W5-Q2) / A5.2: every corpus-authored severity bound (the `min_severity`
        // FLOOR first, then the `max_severity` and deviation ceilings) — applied here too so
        // the xlsx/findings.json artifacts can never disagree with the PDF on a bounded rule
        // (`report_export::build_report_json` applies the SAME bounds, in the SAME relative
        // order, over the SAME corpus), nor with the live scan, which applies them to the
        // findings themselves (`severity_bounds::apply_corpus_severity_bounds`). All three
        // share `bounded_severity`, which includes the C4-R1 unlocated downgrade between the
        // floor and the ceilings; see its doc comment and `raise_to_rule_min_severity`'s for
        // the kind/location preconditions.
        let severity = crate::severity_bounds::bounded_severity(f, corpus);
        // C4-P2: `category_for_finding`/`title_for_finding` (not the bare rule-id-only
        // `category_for` / a raw corpus-or-rule_id join) — an AI-tier finding with no corpus
        // entry of its own gets its real semantic category and, when the P3 class fallback
        // grounds its citation, a human-readable title too — see those functions' doc comments.
        let category = category_for_finding(f, corpus);
        // #696: a finding fitted to a library rule is named by that rule, as it counts under it.
        let fitted_rule_id = crate::rule_fit::fitted_rule(f)
            .unwrap_or_default()
            .to_string();
        let title = if fitted_rule_id.is_empty() {
            title_for_finding(f, corpus)
        } else {
            // The title the library rule's own rows print (`title_for_finding` of a corpus rule).
            corpus
                .and_then(|c| c.get_by_id(&fitted_rule_id))
                .map(|r| r.title.clone())
                .unwrap_or_else(|| crate::client_text::plain_rule_name(&fitted_rule_id))
        };
        let chosen_option_for_rule = crate::run_options::of(chosen_options, &f.repo, &f.rule_id);
        // W3 (2026-09-30), extended C4-P2: the SAME plain-language rewrite the PDF uses for its
        // curated-site headline AND detail — never the raw gate/rule-detail derivation
        // `defect_headline`/`f.detail` alone would give. Both the headline and the detail
        // columns below come from this ONE call, so a floor rule's authored `finding_detail`
        // template rewrites identically in the PDF and the product export — the raw
        // `finding.detail` (gate enforcement prose) is never exported verbatim.
        let (headline, detail) =
            client_headline_and_detail(f, corpus, &title, chosen_option_for_rule);
        // C4-P2: `citation_for_finding` (not the plain `resolve_citation`) — an AI-tier finding
        // with no corpus entry of its own still gets the P3 class fallback's grounded citation
        // here, the SAME citation `build_report_json`'s curated findings/PDF show for it, rather
        // than falling through to "AI-advisory, model-inferred." in the product export only.
        let citation = citation_for_finding(f, corpus);
        let citation_kind = citation.kind.clone();
        // Who found THIS row, never what its rule cites (#1772): see
        // `report_export::how_checked`.
        let provenance = ways_checked.provenance(f);
        let citation_urls = citation
            .sources
            .iter()
            .map(|s| s.url.clone())
            .collect::<Vec<_>>()
            .join("\n");
        // Plain-text artifacts (workbook cells, json/inspection.json, CSV): hard wraps joined and the
        // markdown backticks dropped. The PDF keeps the backticks and sets them as mono.
        // R1-3: kind-aware, so a deviation row falls back to the rule's default option's
        // remediation here exactly as in the PDF data.
        let fix_raw = crate::report_export::resolve_fix_for_row_chosen(
            &f.rule_id,
            corpus,
            f,
            chosen_option_for_rule,
            chosen_options,
        )
        .map(|s| crate::report_export::fix_text::prepare(&s));
        let fix = fix_raw
            .as_deref()
            .map(crate::report_export::fix_text::plain);
        // C4-P3: calibration's effort, else the rule's authored band (see
        // `report_export::resolve_effort`'s doc comment) — never `f.effort` alone, so a
        // deterministic/RLS-replay floor finding with an authored band doesn't render "not
        // estimated this run" here while the PDF's curated findings show a real number.
        let resolved_effort = resolve_effort(f, &f.rule_id, corpus, chosen_option_for_rule);
        let (_, est_hours) = effort_hours_bounds(resolved_effort.as_deref());
        let urgency = crate::report_export::urgency::Urgency::of(f, &severity);

        let (bucket, disposition_kind, disposition_label_str, fp_reason, why_waiting) = if is_fp {
            (
                "",
                None,
                "Ruled out (excluded from every working sheet, see the Ruled out sheet)"
                    .to_string(),
                crate::report_export::client_reason(wire),
                None,
            )
        } else {
            let disposition = classify(f, wire);
            let reason = crate::report_export::client_reason(wire);
            // C3-6: THE single bucket computation, shared verbatim with `build_report_json`'s
            // matrix pass and curated-findings label — never this module's own
            // severity-only `matrix_bucket` call (that was the root cause of the xlsx's
            // bucket counts disagreeing with the PDF/JSON: a hedged or uncited-AI row had no
            // gate here to hold it out of an action tier). C5-8 extends this same shared call
            // with a "has a fix" check, so `chosen_option_for_rule` (already computed above for
            // `fix`/`headline`/`detail`) is threaded through here too.
            let bucket = crate::report_export::effective_bucket_with(
                f,
                disposition,
                &severity,
                corpus,
                report.test_file_count,
                chosen_option_for_rule,
                chosen_options,
            );
            let confirmed = wire.map(|d| d.confirmed_by_client).unwrap_or(false);
            // A merged row exports with a pointer to the row it was merged into.
            let label = crate::report_export::row_disposition_label(
                f,
                disposition,
                &reason,
                bucket,
                confirmed,
            );
            let why_waiting = crate::report_export::row_waiting_reason(
                f,
                disposition,
                &severity,
                corpus,
                report.test_file_count,
                chosen_option_for_rule,
                chosen_options,
                bucket,
            )
            .map(str::to_string);
            (bucket, Some(disposition), label, String::new(), why_waiting)
        };

        let places = row_places(f, is_fp, disposition_kind);

        // #488: the mappings of the rule the row counts under (the library rule a fit moved it
        // to), from the inspection's own rule snapshot.
        let framework_references = Some(crate::framework_refs::references_of_finding(f, corpus));
        rows.push(FindingRow {
            severity,
            headline,
            rule_title: title,
            repo: f.repo.clone(),
            path: f.path.clone(),
            line: f.line,
            rule_id: f.rule_id.clone(),
            fitted_rule_id,
            places_departing: 0,
            place_subject: crate::review_tree::place_subject(f).to_string(),
            category,
            bucket,
            disposition_kind,
            disposition_in_files: DispositionInFiles::of(disposition_kind, &disposition_label_str),
            disposition_label: disposition_label_str,
            effort: resolved_effort.unwrap_or_default(),
            est_hours,
            urgency,
            // C4-P2: the canonical reconciled hedge state (see `is_hedged`/`hedge_confidence`'s
            // doc comment) — never `f.confidence`/`f.needs_review` read directly, so a row
            // `bucket` placed "informational" for a non-confidence reason (an `info`-severity
            // note, a testing-style deviation, an absence-type stance rule) still exports
            // `confidence == "needs-review"` / `needs_review == true` here, matching the
            // executive summary's "held for review" framing — and the two fields can never
            // disagree with each other, since both derive from the same `bucket`+`f` call.
            confidence: hedge_confidence(f, bucket).unwrap_or_default(),
            needs_review: is_hedged(f, bucket),
            why_waiting,
            in_test: f.in_test,
            provenance,
            tool_fixable: f.tool_fixable,
            citation_kind,
            citation_label: citation.label,
            citation_urls,
            framework_references,
            also_matches: crate::report_export::also_matches_titles(&f.also_matches, corpus)
                .into_iter()
                .chain(facts_index.carried_rules(f).iter().cloned())
                .collect::<Vec<_>>()
                .join(", "),
            also_legacy: crate::report_export::also_matches_titles(&f.also_matches, corpus)
                .join(", "),
            also_match_ids: f.also_matches.clone(),
            fix_merged_rules: crate::report_export::merged_rule_fix_parts(
                &f.rule_id,
                corpus,
                f,
                chosen_options,
            )
            .into_iter()
            .map(|m| m.rule_id)
            .collect(),
            status: f.status.clone(),
            snippet: cap_snippet_for_workbook(crate::scan_tools::code_line::shown_code(f)),
            detail,
            why_business: f
                .captures
                .get(crate::ai_audit::agent_finder::reply::FINDER_BUSINESS_CAPTURE)
                .cloned()
                .unwrap_or_default(),
            why_technical: f
                .captures
                .get(crate::ai_audit::agent_finder::reply::FINDER_WHY_CAPTURE)
                .cloned()
                .unwrap_or_default(),
            fix_specific: f
                .fix_specific
                .as_deref()
                .map(crate::report_export::fix_text::plain)
                .filter(|s| !s.is_empty()),
            fix_specific_raw: f
                .fix_specific
                .as_deref()
                .map(crate::report_export::fix_text::prepare)
                .filter(|s| !s.is_empty()),
            fix_raw,
            fixes_in_doubt: crate::report_export::heading_fix::texts_in_doubt(f, corpus)
                .into_iter()
                .flatten()
                .map(|(rule, text)| (rule, crate::report_export::fix_text::prepare(&text)))
                .collect(),
            fix_type: {
                let specific = f
                    .fix_specific
                    .as_deref()
                    .map(crate::report_export::fix_text::plain)
                    .filter(|s| !s.is_empty());
                crate::report_export::fix_type_label(
                    f,
                    specific.is_some(),
                    fix.is_some(),
                    specific.is_some() && specific == fix,
                )
                .to_string()
            },
            fix,
            is_fp,
            fp_reason,
            review_flags: crate::review_flags::flags_of(f).join(", "),
            held: held_reasons(f),
            also_locations: f.also_locations.clone(),
            flagged_by: f.flagged_by.iter().map(CollapsedSource::of).collect(),
            absorbed_fits: crate::rule_fit::absorbed_fits(f, &fits),
            site_count: places.at.len(),
            places,
            // A row that names no file stands under no "Where": it is one place, or the ones it says.
            more_places: crate::conventions::stands_for(f)
                .saturating_sub(usize::from(!f.path.is_empty())),
            kind: camerata_api_types::audit::KindOnWire(f.kind.clone()),
            severity_adjustments: crate::severity_bounds::severity_adjustment_lines(f, corpus)
                .join(" "),
            carried_from: crate::report_export::carried_from(f).unwrap_or_default(),
            reviewer_edited: crate::report_export::is_reviewer_edited(f),
            edit_ids: crate::report_export::edit_ids_of(f),
            multi_repo: report.repos.len() > 1,
            same_credential_note: crate::onboard::credential_cross_ref::note(
                &credentials.also_flagged_in(f),
            ),
            compared_with: f.compared_with.clone(),
            check: reviewed
                .open_check(f)
                .filter(|_| crate::report_export::checks::has_a_place(f))
                .map(|c| crate::report_export::checks::CheckInFiles::of(&c.record.question)),
            facts: facts_index.facts(f),
            escalation_reason: if internal {
                f.review
                    .escalation_reason
                    .map(|reason| reason.as_str().to_string())
                    .unwrap_or_default()
            } else {
                String::new()
            },
            internal_triage: internal.then(|| crate::report_export::internal_triage(f)),
            possible_false_positive: fp_index.as_ref().and_then(|index| index.of(f)),
            possible_duplicate_of: dup_index
                .as_ref()
                .map(|index| index.fix_ids_of(f))
                .unwrap_or_default(),
            possible_duplicate_names: dup_index
                .as_ref()
                .map(|index| duplicate_names(index, f, &group_labels, &row_of))
                .unwrap_or_default(),
        });
    }

    rows.sort_by(|a, b| {
        (
            severity_rank(&a.severity),
            provenance_tier_rank(&a.citation_kind),
            &a.repo,
            &a.path,
            a.line,
        )
            .cmp(&(
                severity_rank(&b.severity),
                provenance_tier_rank(&b.citation_kind),
                &b.repo,
                &b.path,
                b.line,
            ))
    });
    framework_references_switch(&mut rows);

    // One estimate for a Fix: each of its rows states the Fix's, not its own.
    let efforts = subgroups::efforts_by_fix(&rows);
    for r in &mut rows {
        let id = Some(&r.facts.fix_id).filter(|id| !id.is_empty());
        if let Some(effort) = efforts.get(id.unwrap_or(&r.facts.group)) {
            if !(r.is_fp || r.facts.group.is_empty() && id.is_none()) {
                r.est_hours = crate::report_export::estimate::words(effort);
            }
        }
    }

    restate_the_places_departing(&mut rows);
    (rows, dep_rows)
}

/// #488: the package shows framework references only when a row it lists (one not ruled out)
/// has one. Otherwise every row's references are taken away, so no file carries the field, the
/// column or the note, and an export from a snapshot with no mapping is byte for byte what it was.
fn framework_references_switch(rows: &mut [FindingRow]) {
    let shown = rows.iter().any(|r| {
        !r.is_fp
            && r.framework_references
                .as_ref()
                .is_some_and(|refs| !refs.is_empty())
    });
    if !shown {
        for row in rows.iter_mut() {
            row.framework_references = None;
        }
    }
}

/// Whether the package shows framework references (#488): every row carries the list once one
/// does, so the first row answers for all.
pub(crate) fn shows_framework_references(rows: &[&FindingRow]) -> bool {
    rows.iter().any(|r| r.framework_references.is_some())
}

/// Cap a snippet defensively against Excel's 32,767-character cell limit — NOT the PDF's
/// tight ~800-char/~12-line cap (the workbook has room; §3 of the design doc). ~2,000 chars,
/// with an honest truncation marker (never a silent cut).
const WORKBOOK_SNIPPET_MAX_CHARS: usize = 2000;

fn cap_snippet_for_workbook(snippet: &str) -> String {
    if snippet.chars().count() <= WORKBOOK_SNIPPET_MAX_CHARS {
        return snippet.to_string();
    }
    let mut out: String = snippet.chars().take(WORKBOOK_SNIPPET_MAX_CHARS).collect();
    out.push_str("\n... (truncated)");
    out
}

// ── M8: cells that fit, and every source row on the All source rows sheet ──────────

/// Excel refuses a cell over 32,767 characters, and `rust_xlsxwriter` turns that into an error
/// that aborts the whole export. Nothing may be written past this, so it sits a little under the
/// limit to leave room for the pointer text.
const WORKBOOK_CELL_HARD_MAX_CHARS: usize = 30_000;

/// The most a cell that lists places shows before the rest goes to All source rows. Far under the
/// hard limit: a cell of 30,000 characters cannot be read, and the sheet beside it can.
const SITE_LIST_CELL_MAX_CHARS: usize = 8_000;

/// The sheet that holds every source row, so a cell that lists many places can point at it by name.
/// Its name is the vocabulary's.
const SOURCE_ROWS_SHEET: &str = vocabulary::ALL_SOURCE_ROWS;

/// Data rows per All source rows sheet. A sheet holds 1,048,576 rows including the header; a report with
/// more rows than this continues on "All source rows (2)" and so on rather than dropping any.
const SOURCE_ROWS_SHEET_MAX_ROWS: usize = 1_000_000;

/// How many rows carry the possible false positive flag, and how many of those a reviewer has
/// decided: ruled out, or any decision other than none yet. Ruled-out rows count, so the second
/// number reaches the first once every flagged row is decided.
fn possible_false_positive_counts(rows: &[FindingRow]) -> (usize, usize) {
    let flagged: Vec<&FindingRow> = rows
        .iter()
        .filter(|r| r.possible_false_positive.is_some())
        .collect();
    let decided = flagged
        .iter()
        .filter(|r| r.is_fp || sheets::row_is_decided(r))
        .count();
    (flagged.len(), decided)
}

/// The other causes at the place of `f`, each by what it is about with its id beside it, as the
/// review screen names them. `row_of` finds a row by its site key.
fn duplicate_names(
    index: &crate::possible_duplicate::DupIndex,
    f: &crate::onboard::Finding,
    group_labels: &std::collections::HashMap<&str, &str>,
    row_of: &std::collections::HashMap<&str, &crate::onboard::Finding>,
) -> Vec<String> {
    index
        .of(f)
        .iter()
        .zip(index.fix_ids_of(f))
        .map(|(link, id)| {
            let label = group_labels.get(link.group_id.as_str()).copied();
            let row = row_of.get(link.key.as_str()).copied();
            vocabulary::fix_named(&link.title(label, row), &id)
        })
        .collect()
}

/// How many causes (Fixes) have a row hinted as a possible duplicate of another cause, and how many
/// of those are decided: every hinted row of the Fix ruled out or given any decision. Ruled-out
/// rows count, so the second number reaches the first once every hinted Fix is decided.
fn possible_duplicate_counts(rows: &[FindingRow]) -> (usize, usize) {
    let mut fixes: std::collections::BTreeMap<&str, bool> = std::collections::BTreeMap::new();
    for r in rows.iter().filter(|r| !r.possible_duplicate_of.is_empty()) {
        let decided = r.is_fp || sheets::row_is_decided(r);
        let all = fixes.entry(r.facts.fix_id.as_str()).or_insert(true);
        *all &= decided;
    }
    (fixes.len(), fixes.values().filter(|d| **d).count())
}

/// What a cell ends with when prose (not a site list) had to be cut to fit. The full text is in
/// `json/inspection.json` and the `json/` and `csv/` files of the same export, none of which has a cell
/// limit.
const CELL_CUT_POINTER: &str = concat!(
    "\n[cut to fit Excel's 32,767-character cell limit: the full text \
     is in ",
    camerata_api_types::pkg_inspection_json!(),
    " and the ",
    camerata_api_types::pkg_json_dir!(),
    " and ",
    camerata_api_types::pkg_csv_dir!(),
    " files of this export]"
);

/// `text` as a cell may hold it: unchanged when it fits, otherwise cut on a character boundary
/// with [`CELL_CUT_POINTER`] at the end. The last line of defence for every cell this module
/// writes, so no input can abort the export. Site lists do not rely on it: [`site_list_cell`]
/// moves them whole to the Sites sheet instead.
fn fit_cell(text: &str) -> std::borrow::Cow<'_, str> {
    if text.chars().count() <= WORKBOOK_CELL_HARD_MAX_CHARS {
        return std::borrow::Cow::Borrowed(text);
    }
    let keep = WORKBOOK_CELL_HARD_MAX_CHARS - CELL_CUT_POINTER.chars().count();
    let mut out: String = text.chars().take(keep).collect();
    out.push_str(CELL_CUT_POINTER);
    std::borrow::Cow::Owned(out)
}

/// A worksheet whose text can only be written through [`fit_cell`]. Every sheet-writing function
/// in this module takes this, never a raw `rust_xlsxwriter::Worksheet`, and the raw string
/// writers (which abort the whole export on a cell over Excel's limit) are called only inside
/// this `impl`. A new sheet therefore cannot skip the cap; a source-scan test
/// (`no_raw_string_writer_outside_capped_sheet`) fails if a raw call appears anywhere else.
pub(crate) use capped_sheet::CappedSheet;

/// Its own module so the wrapped worksheet is private to it: no other code in the crate can
/// reach the raw writers through the field.
mod capped_sheet {
    use super::{fit_cell, Color, Format, Worksheet, XlsxError};

    pub(crate) struct CappedSheet<'a>(&'a mut Worksheet);

    impl<'a> CappedSheet<'a> {
        pub(crate) fn new(ws: &'a mut Worksheet) -> Self {
            Self(ws)
        }

        pub(crate) fn write_text(
            &mut self,
            row: u32,
            col: u16,
            text: impl AsRef<str>,
        ) -> Result<&mut Self, XlsxError> {
            self.0
                .write_string(row, col, fit_cell(text.as_ref()).into_owned())?;
            Ok(self)
        }

        pub(crate) fn write_text_with_format(
            &mut self,
            row: u32,
            col: u16,
            text: impl AsRef<str>,
            format: &Format,
        ) -> Result<&mut Self, XlsxError> {
            self.0.write_string_with_format(
                row,
                col,
                fit_cell(text.as_ref()).into_owned(),
                format,
            )?;
            Ok(self)
        }

        pub(crate) fn write_number(
            &mut self,
            row: u32,
            col: u16,
            number: f64,
        ) -> Result<&mut Self, XlsxError> {
            self.0.write_number(row, col, number)?;
            Ok(self)
        }

        pub(crate) fn write_number_with_format(
            &mut self,
            row: u32,
            col: u16,
            number: f64,
            format: &Format,
        ) -> Result<&mut Self, XlsxError> {
            self.0.write_number_with_format(row, col, number, format)?;
            Ok(self)
        }

        /// An internal-link cell drawn with `format`. The link text is a name from the
        /// vocabulary or a label, so it is capped like any other text.
        pub(crate) fn write_link_with_format(
            &mut self,
            row: u32,
            col: u16,
            link: &str,
            text: &str,
            format: &Format,
        ) -> Result<&mut Self, XlsxError> {
            let url = rust_xlsxwriter::Url::new(link).set_text(fit_cell(text).as_ref());
            self.0.write_url_with_format(row, col, url, format)?;
            Ok(self)
        }

        /// A note (a comment box) on a cell.
        pub(crate) fn insert_note(
            &mut self,
            row: u32,
            col: u16,
            text: &str,
        ) -> Result<&mut Self, XlsxError> {
            let note = rust_xlsxwriter::Note::new(fit_cell(text).as_ref());
            self.0.insert_note(row, col, &note)?;
            Ok(self)
        }

        /// Group `first_col..=last_col` and collapse the group (the columns start hidden, with a
        /// plus sign beside them to open).
        pub(crate) fn group_columns_collapsed(
            &mut self,
            first_col: u16,
            last_col: u16,
        ) -> Result<&mut Self, XlsxError> {
            self.0.group_columns_collapsed(first_col, last_col)?;
            Ok(self)
        }

        pub(crate) fn set_name(&mut self, name: &str) -> Result<&mut Self, XlsxError> {
            self.0.set_name(name)?;
            Ok(self)
        }

        pub(crate) fn set_tab_color(&mut self, color: Color) -> &mut Self {
            self.0.set_tab_color(color);
            self
        }

        pub(crate) fn set_column_width(
            &mut self,
            col: u16,
            width: f64,
        ) -> Result<&mut Self, XlsxError> {
            self.0.set_column_width(col, width)?;
            Ok(self)
        }

        pub(crate) fn set_row_height(
            &mut self,
            row: u32,
            height: impl Into<f64>,
        ) -> Result<&mut Self, XlsxError> {
            self.0.set_row_height(row, height)?;
            Ok(self)
        }

        pub(crate) fn set_freeze_panes(
            &mut self,
            row: u32,
            col: u16,
        ) -> Result<&mut Self, XlsxError> {
            self.0.set_freeze_panes(row, col)?;
            Ok(self)
        }

        pub(crate) fn autofilter(
            &mut self,
            first_row: u32,
            first_col: u16,
            last_row: u32,
            last_col: u16,
        ) -> Result<&mut Self, XlsxError> {
            self.0
                .autofilter(first_row, first_col, last_row, last_col)?;
            Ok(self)
        }
    }
}

/// A list of places as one cell, one per line. When it would pass [`SITE_LIST_CELL_MAX_CHARS`]
/// the cell shows the first places that fit and ends with "and N more places, see All source
/// rows sheet", where N is exactly the number left out. Every place is on that sheet whether or
/// not the cell shows it, so the cell is only ever a convenience.
fn site_list_cell(items: &[String]) -> String {
    site_list_cell_within(items, SITE_LIST_CELL_MAX_CHARS)
}

fn site_list_cell_within(items: &[String], max_chars: usize) -> String {
    let total: usize = items.iter().map(|s| s.chars().count() + 1).sum();
    if total <= max_chars + 1 {
        return items.join("\n");
    }
    let pointer =
        |left_out: usize| format!("and {left_out} more places, see {SOURCE_ROWS_SHEET} sheet");
    // The pointer is sized for the worst case (every site left out) so it always fits.
    let reserved = pointer(items.len()).chars().count() + 1;
    let mut shown: Vec<&str> = Vec::new();
    let mut used = 0usize;
    for item in items {
        let cost = item.chars().count() + 1;
        if used + cost + reserved > max_chars {
            break;
        }
        used += cost;
        shown.push(item);
    }
    let mut out = shown.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(&pointer(items.len() - shown.len()));
    out
}

/// A list the release gate reads back, as one cell: `items` joined by `separator`, or past
/// [`SITE_LIST_CELL_MAX_CHARS`] the first ones that fit and how many more `noun` the JSON file
/// lists. The sheet and the gate both call this, so a long list is one form on both sides.
pub(crate) fn listed_cell(items: &[String], separator: &str, noun: &str) -> String {
    let joined = items.join(separator);
    if joined.chars().count() <= SITE_LIST_CELL_MAX_CHARS {
        return joined;
    }
    let pointer = |left_out: usize| {
        let json = camerata_api_types::package_paths::INSPECTION_JSON;
        crate::report_export::counts_prose::more_line(left_out, &format!("more {noun}, see {json}"))
    };
    // Sized for the worst case (every item left out) so the pointer always fits.
    let reserved = pointer(items.len()).chars().count() + 1;
    let mut shown = 0usize;
    let mut used = 0usize;
    for item in items {
        let cost = item.chars().count() + separator.chars().count();
        if used + cost + reserved > SITE_LIST_CELL_MAX_CHARS {
            break;
        }
        used += cost;
        shown += 1;
    }
    let mut out = items[..shown].join(separator);
    if shown > 0 {
        out.push_str(if separator == "\n" { "\n" } else { " " });
    }
    out.push_str(&pointer(items.len() - shown));
    out
}

/// The row of the export a source row hangs under.
#[derive(Clone, Copy)]
enum SiteParent<'a> {
    Problem(&'a FindingRow),
    Dependency(&'a DepRow),
}

/// One row of the All source rows sheet: one place of one problem, in full.
struct SiteRow<'a> {
    rule_id: String,
    repo: String,
    path: String,
    line: usize,
    /// "Primary", "Collapsed source", "Also found", "Also affected" or "Also flagged here".
    site_type: &'static str,
    severity: String,
    snippet: String,
    /// The sheet the problem's own row is on.
    listed_on: &'static str,
    headline: String,
    /// The problem's review level and fix, the same on every source row of the problem.
    facts: crate::report_export::RowFacts,
    parent: SiteParent<'a>,
}

/// The All source rows sheet's rows: for every row of the export (ruled-out ones included) its own
/// place first, then every place a merge absorbed into it, none left out. This is the full list
/// that the capped "Also found at" and "Where" cells point at. `rows` is in the order the sheet
/// prints them: the problems in the order of All problems first.
fn build_site_rows<'a>(rows: &[&'a FindingRow], deps: &'a [DepRow]) -> Vec<SiteRow<'a>> {
    use vocabulary as v;
    let mut out = Vec::new();
    for row in rows.iter().copied() {
        let listed_on = if row.is_fp {
            v::RULED_OUT
        } else {
            match kind_sheet(row) {
                KindSheet::Findings => v::ALL_PROBLEMS,
                KindSheet::Conventions => v::YOUR_CONVENTIONS,
                KindSheet::Coverage => v::NOT_CHECKED,
            }
        };
        out.push(SiteRow {
            rule_id: row.rule_id.clone(),
            repo: row.repo.clone(),
            path: row.path.clone(),
            line: row.line,
            site_type: v::ROLE_PRIMARY,
            severity: row.severity.clone(),
            snippet: row.snippet.clone(),
            listed_on,
            headline: row.headline.clone(),
            facts: row.facts.clone(),
            parent: SiteParent::Problem(row),
        });
        // Amendment A1: every source collapsed into this row keeps its own line, as its own row.
        for source in &row.flagged_by {
            out.push(SiteRow {
                rule_id: source.rule_id.clone(),
                repo: row.repo.clone(),
                path: source.path.clone(),
                line: source.line,
                site_type: v::ROLE_COLLAPSED,
                severity: row.severity.clone(),
                snippet: row.snippet.clone(),
                listed_on,
                headline: row.headline.clone(),
                facts: row.facts.clone(),
                parent: SiteParent::Problem(row),
            });
        }
        let split =
            crate::report_export::split_absorbed(row.places.at[0].clone(), &row.also_locations);
        let absorbed = split
            .other_sites
            .into_iter()
            .map(|l| {
                (
                    l,
                    if l.consequence {
                        v::ROLE_ALSO_AFFECTED
                    } else {
                        v::ROLE_ALSO_FOUND
                    },
                )
            })
            .chain(
                split
                    .same_place
                    .into_iter()
                    .map(|(l, _)| (l, v::ROLE_ALSO_FLAGGED)),
            );
        for (l, site_type) in absorbed {
            out.push(SiteRow {
                rule_id: l.rule_id.clone(),
                repo: if l.repo.is_empty() {
                    row.repo.clone()
                } else {
                    l.repo.clone()
                },
                path: l.path.clone(),
                line: l.line,
                site_type,
                severity: if l.severity.trim().is_empty() {
                    row.severity.clone()
                } else {
                    l.severity.trim().to_ascii_lowercase()
                },
                snippet: cap_snippet_for_workbook(&l.snippet),
                listed_on,
                headline: l.headline.clone(),
                facts: row.facts.clone(),
                parent: SiteParent::Problem(row),
            });
        }
    }
    // A dependency advisory is a place of the report too: its own row, on the Dependencies sheet.
    for dep in deps {
        out.push(SiteRow {
            rule_id: crate::dep_audit::DEP_AUDIT_RULE_ID.to_string(),
            repo: dep.repo.clone(),
            path: dep.path.clone(),
            line: 0,
            site_type: v::ROLE_PRIMARY,
            severity: dep.severity.clone(),
            snippet: dep.package.clone(),
            listed_on: v::DEPENDENCIES,
            headline: dep.advisory.clone(),
            facts: dep.facts.clone(),
            parent: SiteParent::Dependency(dep),
        });
    }
    out
}

/// Delegates to `report_export::severity_rank` (C3-6) rather than keeping its own copy of the
/// mapping — this module's severity-based sorts/ranks (row order, worst-severity labels, tab
/// colors) must use the exact same rank as the matrix's within-bucket sort, never a second
/// hand-maintained copy that could silently drift from it.
fn severity_rank(sev: &str) -> u8 {
    crate::report_export::severity_rank(sev)
}

fn title_case(sev: &str) -> String {
    let mut chars = sev.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
    }
}

/// The worst severity among `rows`, title-cased; "Clean" for none.
fn worst_severity_label(rows: &[&FindingRow]) -> String {
    rows.iter()
        .map(|r| severity_rank(&r.severity))
        .min()
        .map(|rank| match rank {
            0 => "Critical",
            1 => "High",
            2 => "Medium",
            _ => "Low",
        })
        .unwrap_or("Clean")
        .to_string()
}

/// Sheet-name sanitizer: strip Excel's reserved `[ ] : * ? / \` characters, truncate to 31
/// chars, and dedupe with a `" (2)"`/`" (3)"`/... suffix (never a silent name collision that
/// would otherwise get auto-renamed unpredictably by `rust_xlsxwriter`/Excel).
fn sanitize_sheet_name(name: &str, used: &mut HashSet<String>) -> String {
    let cleaned: String = name.chars().filter(|c| !"[]:*?/\\".contains(*c)).collect();
    let cleaned = if cleaned.trim().is_empty() {
        "Sheet".to_string()
    } else {
        cleaned
    };
    let base: String = cleaned.chars().take(31).collect();
    if !used.contains(&base) {
        used.insert(base.clone());
        return base;
    }
    let mut n = 2;
    loop {
        let suffix = format!(" ({n})");
        let max_base_len = 31usize.saturating_sub(suffix.chars().count());
        let truncated_base: String = cleaned.chars().take(max_base_len).collect();
        let candidate = format!("{truncated_base}{suffix}");
        if !used.contains(&candidate) {
            used.insert(candidate.clone());
            return candidate;
        }
        n += 1;
    }
}

// ── Pass 3: the kind partition (which sheet a row's own columns make sense on) ─────────

/// Which worksheet a row belongs on, decided by its KIND and nothing else. See the module
/// doc comment's table for the rationale per kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KindSheet {
    /// Something is wrong at a site: `Defect`, `Deviation`, and — deliberately — a row whose
    /// producer assigned NO kind at all.
    Findings,
    /// `ConventionObserved` / `NoConvention`: what the codebase does, with nothing wrong.
    Conventions,
    /// `NotAssessed`: armed but not evaluable. A coverage disclosure, so it renders in the
    /// Coverage sheet's own "could not complete" section.
    Coverage,
}

/// A place as a cell prints it.
pub(crate) fn place_label_of(at: &crate::onboard::SitePlace, with_repo: bool) -> String {
    subgroups::place_label(at, with_repo)
}

impl FindingRow {
    /// The open check of the row.
    pub(crate) fn check(&self) -> Option<&crate::report_export::checks::CheckInFiles> {
        self.check.as_ref()
    }

    pub(crate) fn severity_shown(&self) -> &str {
        &self.severity
    }

    /// Every place the row names, its own first.
    pub(crate) fn found_at(&self) -> &[crate::onboard::SitePlace] {
        &self.places.at
    }

    /// The row's own fix with its code-span backticks intact: the one written for it, else its
    /// rule's, without what other rules at the place ask for. Empty when it has none.
    fn own_fix_raw(&self) -> &str {
        if let Some((_, own)) = self.fixes_in_doubt.first() {
            return own;
        }
        self.fix_specific_raw
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .or(self.fix_raw.as_deref())
            .map(|t| crate::report_export::heading_fix::own_part(&self.rule_title, t))
            .unwrap_or_default()
    }

    /// The rule this row is named by and counts under: the library rule it was fitted to (#616,
    /// #696), else its own. The ONE reading for every surface that lists or counts a row's rule.
    pub(crate) fn counted_rule_id(&self) -> &str {
        if self.fitted_rule_id.is_empty() {
            &self.rule_id
        } else {
            &self.fitted_rule_id
        }
    }

    /// The finder's own name for a row fitted to a library rule; `None` for any other row.
    pub(crate) fn fitted_from(&self) -> Option<&str> {
        (!self.fitted_rule_id.is_empty()).then_some(self.rule_id.as_str())
    }

    /// The rule `id`, one of the ids of this row (its own or one merged into it), counts under:
    /// the library rule a made-up id was fitted to (#696, #742), else `id` itself.
    pub(crate) fn counted_id_of<'a>(&'a self, id: &'a str) -> &'a str {
        if id == self.rule_id {
            return self.counted_rule_id();
        }
        self.absorbed_fits.get(id).map_or(id, String::as_str)
    }

    /// `id` as a Rule ids cell writes it: a made-up id fitted to a library rule is listed under
    /// that rule, with the made-up id as detail ("LIB (filed by the finder as AI-X)").
    pub(crate) fn rule_ids_entry(&self, id: &str) -> String {
        match self.counted_id_of(id) {
            counted if counted != id => vocabulary::fitted_rule_ids(counted, id),
            _ => id.to_string(),
        }
    }
}

impl crate::review_tree::PlaceRow for FindingRow {
    fn place_subject(&self) -> &str {
        &self.place_subject
    }
    fn place_repo(&self) -> &str {
        &self.repo
    }
    fn place_path(&self) -> &str {
        &self.path
    }
    fn place_line(&self) -> usize {
        self.line
    }
    fn place_rule_id(&self) -> &str {
        &self.rule_id
    }
    fn place_severity(&self) -> &str {
        &self.severity
    }
    fn place_bucket(&self) -> &str {
        self.bucket
    }
}

/// What kind of row a counted row is, by the sheet it lands on (the same decision as
/// [`kind_sheet`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CountKind {
    Problem,
    Convention,
    NotChecked,
}

/// One exported row as the counts object reads it: only what counting needs.
#[derive(Debug, Clone)]
pub(crate) struct CountRow {
    pub repo: String,
    pub path: String,
    pub line: usize,
    pub severity: String,
    pub bucket: &'static str,
    pub ruled_out: bool,
    pub kind: CountKind,
    pub tool_preview: bool,
    pub escalated: bool,
    /// Its severity depends on a check nobody has made yet.
    pub open_check: bool,
    /// A person read this row (its review level is `personally_reviewed`).
    pub reviewed_in_person: bool,
    /// Nobody decided this row: the package says so in one wording.
    pub undecided: bool,
    /// The reviewer edited this row and decided nothing ([`Self::undecided`] is true too).
    pub edited: bool,
    /// The reviewer proposes to accept the risk and the client has not confirmed it.
    pub waits_for_the_client: bool,
    /// The package calls the row unsure: it marks it `needs_review`, or lists it as waiting.
    pub unsure: bool,
    pub rule_id: String,
    /// The library rule the row was fitted to (#696), empty for any other row: see
    /// [`Self::counted_rule_id`]. The place key keeps the row's own `rule_id`.
    pub fitted_rule_id: String,
    pub place_subject: String,
}

impl CountRow {
    /// The rule the row counts under, as [`FindingRow::counted_rule_id`].
    pub fn counted_rule_id(&self) -> &str {
        if self.fitted_rule_id.is_empty() {
            &self.rule_id
        } else {
            &self.fitted_rule_id
        }
    }
}

impl crate::review_tree::PlaceRow for CountRow {
    fn place_subject(&self) -> &str {
        &self.place_subject
    }
    fn place_repo(&self) -> &str {
        &self.repo
    }
    fn place_path(&self) -> &str {
        &self.path
    }
    fn place_line(&self) -> usize {
        self.line
    }
    fn place_rule_id(&self) -> &str {
        &self.rule_id
    }
    fn place_severity(&self) -> &str {
        &self.severity
    }
    fn place_bucket(&self) -> &str {
        self.bucket
    }
}

/// The rows of one export partition, reduced to what [`crate::report_export::report_counts`]
/// counts, with the dependency rows and the fixes that still have something to change.
pub(crate) struct CountingView {
    pub rows: Vec<CountRow>,
    pub dependency_rows: usize,
    /// Of those, the advisories nobody decided or edited.
    pub dependencies_undecided: usize,
    /// Of those, the advisories the reviewer edited and did not decide.
    pub dependencies_edited: usize,
    /// Of those, the advisories that wait for the client's confirmation.
    pub dependencies_waiting_for_the_client: usize,
    /// The places of other rules that ruled-out rows carry in THIS (reviewed, overlaid) report
    /// and that stay open ([`open_beside_ruled_out`]). The counts read them here and nowhere
    /// else, so a place a ruling already split into a problem of its own is never counted twice.
    pub open_beside_ruled_out: Vec<OpenSiteJson>,
    /// Fixes with a place still to change: the Fix plan rows and the tickets.
    pub fix_ids_to_do: std::collections::HashSet<String>,
    /// The severity rank of each of those Fixes (0 critical to 3 low), by the one Fix severity
    /// rule ([`subgroups::fix_severity_rank`]) the plan prints (#626).
    pub fix_severities_to_do: Vec<usize>,
    /// Fixes with problems and nothing left to do: every problem accepted as risk or covered by a
    /// baseline record or a waiver.
    pub fixes_accepted: usize,
    /// The Tasks of the plan, one entry for each (#690): how many Fixes it covers and the rank of
    /// its severity (0 critical to 3 low), the highest among those Fixes. The Fixes add up to the
    /// Fixes to do.
    pub tasks: Vec<(usize, usize)>,
}

/// The counting view of `reviewed`: ONE partition pass, shared with every other consumer's
/// definition of a row (`partition_rows_for`).
pub(crate) fn counting_view(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    chosen_options: &HashMap<String, String>,
    internal: bool,
) -> CountingView {
    let (all_rows, dep_rows) = partition_rows_for(reviewed, corpus, chosen_options, internal);
    // The Fixes of the plan: those with a place still to change (not ruled out, not accepted),
    // including those that wait for a decision. ONE fold of the Fixes, the one list the Fix plan,
    // the tickets, the Tasks sheet and inspection.json print ([`subgroups::plan_facts`]), serves
    // the Fixes to do, Fixes by severity and the Tasks (#742): a second fold that keeps the
    // accepted Fixes could give a Fix another severity or another main rule than the plan prints.
    let to_do = sheets::fixes_with_problems(&all_rows, &dep_rows);
    let plan_list = subgroups::plan_facts(reviewed, &all_rows, &dep_rows, corpus);
    let fix_ids_to_do: std::collections::HashSet<String> =
        plan_list.iter().map(|g| g.id.clone()).collect();
    let fix_severities_to_do: Vec<usize> = plan_list
        .iter()
        .map(|g| crate::report_export::counts::tier_rank(&g.severity.to_ascii_lowercase()))
        .collect();
    // The Fixes with problems and nothing left to do, without folding them: the Fixes of the
    // review tree with a problem row or an advisory and none still to change. This is the gate's
    // own reading (`release_gate::counts_check`), over the same Fix list inspection.json carries.
    // An open question nobody settled is neither to do nor accepted, so its Fix is in no count.
    let has_problem: std::collections::HashSet<String> = all_rows
        .iter()
        .filter(|r| !r.is_fp && kind_sheet(r) == KindSheet::Findings)
        .filter(|r| !sheets::is_unsettled_question(r))
        .map(|r| r.facts.fix_id.clone())
        .chain(dep_rows.iter().map(|d| d.facts.fix_id.clone()))
        .filter(|id| !id.is_empty())
        .collect();
    let report = reviewed.report();
    let fixes_accepted = crate::review_tree::FixIndex::new(report.tree.as_ref(), &report.findings)
        .fixes()
        .iter()
        .filter(|n| has_problem.contains(&n.id) && !to_do.contains(&n.id))
        .count();
    // The Tasks of the plan: the one rule ([`tasks::tasks_of`]) over the Fixes to do. Which Fixes
    // share a Task does not depend on their order.
    let plan: Vec<&subgroups::FixFacts> = plan_list.iter().collect();
    let task_facts: Vec<(usize, usize)> = tasks::tasks_of(&plan)
        .iter()
        .map(|t| {
            (
                t.fixes.len(),
                crate::report_export::counts::tier_rank(&t.severity.to_ascii_lowercase()),
            )
        })
        .collect();
    let rows = all_rows
        .iter()
        .map(|r| CountRow {
            repo: r.repo.clone(),
            path: r.path.clone(),
            line: r.line,
            severity: r.severity.clone(),
            bucket: r.bucket,
            ruled_out: r.is_fp,
            kind: match kind_sheet(r) {
                KindSheet::Findings => CountKind::Problem,
                KindSheet::Conventions => CountKind::Convention,
                KindSheet::Coverage => CountKind::NotChecked,
            },
            tool_preview: r.provenance.starts_with("Preview:"),
            escalated: r.facts.escalated,
            open_check: r.check.is_some(),
            reviewed_in_person: r.facts.review_level == "personally_reviewed",
            undecided: !r.is_fp && vocabulary::is_undecided(&r.disposition_label),
            edited: !r.is_fp && vocabulary::is_edited_not_decided(&r.disposition_label),
            waits_for_the_client: !r.is_fp
                && vocabulary::waits_for_the_client(&r.disposition_label),
            unsure: r.needs_review || r.bucket == "held",
            rule_id: r.rule_id.clone(),
            fitted_rule_id: r.fitted_rule_id.clone(),
            place_subject: r.place_subject.clone(),
        })
        .collect();
    CountingView {
        open_beside_ruled_out: open_beside_ruled_out(reviewed),
        rows,
        dependency_rows: dep_rows.len(),
        dependencies_undecided: dep_rows
            .iter()
            .filter(|d| vocabulary::is_undecided(&d.disposition_label))
            .filter(|d| !vocabulary::is_edited_not_decided(&d.disposition_label))
            .count(),
        dependencies_edited: dep_rows
            .iter()
            .filter(|d| vocabulary::is_edited_not_decided(&d.disposition_label))
            .count(),
        dependencies_waiting_for_the_client: dep_rows
            .iter()
            .filter(|d| vocabulary::waits_for_the_client(&d.disposition_label))
            .count(),
        fix_ids_to_do,
        fix_severities_to_do,
        fixes_accepted,
        tasks: task_facts,
    }
}

/// Set this thread's count of folds of the Fixes to zero (tests only).
#[cfg(test)]
pub(crate) fn reset_fix_folds() {
    subgroups::FIX_FOLDS.with(|n| n.set(0));
}

/// Count `folds` more on this thread, made by a thread that helped it (tests only).
#[cfg(test)]
pub(crate) fn add_fix_folds(folds: usize) {
    subgroups::FIX_FOLDS.with(|n| n.set(n.get() + folds));
}

/// How many times this thread folded the Fixes since [`reset_fix_folds`] (tests only).
#[cfg(test)]
pub(crate) fn fix_folds() -> usize {
    subgroups::FIX_FOLDS.with(std::cell::Cell::get)
}

/// The severity rank (0 critical to 3 low) of each Fix of the plan, by Fix id, as the Fix plan
/// prints it (tests only).
#[cfg(test)]
pub(crate) fn plan_severity_ranks(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
) -> std::collections::BTreeMap<String, usize> {
    let (rows, deps) = partition_rows_for(reviewed, corpus, &HashMap::new(), false);
    subgroups::plan_facts(reviewed, &rows, &deps, corpus)
        .into_iter()
        .map(|g| {
            let rank = crate::report_export::counts::tier_rank(&g.severity.to_ascii_lowercase());
            (g.id, rank)
        })
        .collect()
}

/// The ONE kind→sheet decision, so no sheet writer re-derives it and two of them can never
/// disagree (which would either duplicate a row or lose it entirely).
fn kind_sheet(row: &FindingRow) -> KindSheet {
    kind_sheet_for(row.kind.0.as_ref())
}

/// [`kind_sheet`] over the kind alone.
fn kind_sheet_for(kind: Option<&FindingKind>) -> KindSheet {
    match kind {
        // An absent kind is NOT a synonym for `Defect` on the wire (A5.6), but for ROUTING it
        // must land with the accusing rows: the honest failure mode for an unmapped emission
        // path is "visible in the wrong tab", never "quietly filed as an observation".
        None | Some(FindingKind::Defect) | Some(FindingKind::Deviation(_)) => KindSheet::Findings,
        Some(FindingKind::ConventionObserved(_)) | Some(FindingKind::NoConvention(_)) => {
            KindSheet::Conventions
        }
        Some(FindingKind::NotAssessed(_)) => KindSheet::Coverage,
    }
}

/// A rule's human-readable title, or its id when the corpus has no entry (an AI-tier rule id,
/// a synthetic/test rule). The ONE place that fallback is decided, shared by the Coverage,
/// Deviations and Conventions sheets.
fn rule_title(rule_id: &str, corpus: Option<&camerata_rules::RuleSet>) -> String {
    corpus
        .and_then(|c| c.get_by_id(rule_id))
        .map(|r| r.title.clone())
        .unwrap_or_else(|| rule_id.to_string())
}

/// `path:line` for a row's own site plus every merge-absorbed site, with a consequence site
/// labeled exactly as the findings sheet's "Also found at" column labels it. Client-facing:
/// no raw rule ids (each absorbed site's own rule identity travels in `json/inspection.json`'s
/// `also_locations` entries, which is where a machine consumer reads it).
fn site_locations(row: &FindingRow) -> Vec<String> {
    place_labels(&[row], &row.places.at)
}

/// `places` of `rows` as a cell prints them; a row with no file has none to print.
///
/// "(also affected)" is for a place that is only a consequence of another one: where a row names
/// the place itself, the label would say too little (#1801).
fn place_labels(rows: &[&FindingRow], places: &[crate::onboard::SitePlace]) -> Vec<String> {
    let mut affected = std::collections::HashSet::new();
    let mut named = std::collections::HashSet::new();
    for row in rows {
        let own = &row.places.at[0];
        let (consequences, sites): (Vec<_>, Vec<_>) =
            row.also_locations.iter().partition(|l| l.consequence);
        let consequences: std::collections::HashSet<_> =
            consequences.into_iter().map(|l| l.place(own)).collect();
        // The row's own place and those of the sources folded into it, and its merged sites.
        let beside = row.places.at.iter().filter(|at| !consequences.contains(at));
        named.extend(beside.cloned());
        named.extend(sites.into_iter().map(|l| l.place(own)));
        affected.extend(consequences);
    }
    affected.retain(|at| !named.contains(at));
    let multi_repo = rows.iter().any(|r| r.multi_repo);
    places
        .iter()
        .filter(|(_, path, ..)| !path.is_empty())
        .map(|at| {
            let label = site_label(multi_repo, &at.0, &at.1, at.2);
            if affected.contains(at) {
                format!("{label} (also affected)")
            } else {
                label
            }
        })
        .collect()
}

/// One site as a cell prints it: `path:line`, and `repo/path:line` when the project has several
/// repos, because the same path is a different place in each of them.
fn site_label(multi_repo: bool, repo: &str, path: &str, line: usize) -> String {
    if multi_repo && !repo.is_empty() {
        format!("{repo}/{path}:{line}")
    } else {
        format!("{path}:{line}")
    }
}

/// The "Also flagged here as <headline> (<severity>)" notes of a row: members absorbed at a
/// place already named, which are not other sites.
fn flagged_here_notes(row: &FindingRow) -> Vec<String> {
    crate::report_export::split_absorbed(row.places.at[0].clone(), &row.also_locations)
        .same_place
        .into_iter()
        .map(|(l, at_own)| crate::report_export::flagged_sentence(l, at_own, None))
        .collect()
}

/// One row of the `Deviations` sheet — ONE row per RULE, not per site.
///
/// The deviation payload is group-level by construction ([`camerata_api_types::audit::
/// DeviationKind`]: "All counts are GROUP-level (per rule, across the whole scan), repeated
/// verbatim on every deviating row for that rule"). Rendering it per site repeats the same
/// two numbers down N rows and still leaves the reader to work out that they are the same
/// group. At rule grain the owner's canonical sentence — "2 of 47 sites deviate from
/// URI-versioned endpoints" — is three adjacent columns, with no prose to parse.
#[derive(Serialize)]
struct DeviationGroupRow {
    /// The service the group belongs to, set only when the project has several repos: each
    /// service is assessed on its own, so its deviations are counted against its own convention.
    #[serde(skip_serializing_if = "String::is_empty")]
    repo: String,
    category: String,
    rule_title: String,
    rule_id: String,
    /// The convention the codebase itself predominantly follows, verbatim from the payload
    /// (authored corpus text, never model prose).
    convention_label: String,
    /// NUMERATOR: the length of `locations` and the places the rows name beyond their own
    /// ([`Departing::number`]). The number the run stored is not read (#1772).
    deviating_sites: usize,
    /// DENOMINATOR, or `None` when the producer could not count honestly. Rendered as an
    /// explicit "not counted", never as 0 and never fabricated.
    assessed_sites: Option<usize>,
    worst_severity: String,
    /// Every deviating `path:line` the workbook knows about, absorbed merge sites included.
    locations: Vec<String>,
    /// The rule's authored, client-facing remediation — one convention, one fix. Blank when
    /// the rule has no authored remediation (never fabricated).
    recommended_fix: String,
    /// D8: the label for `recommended_fix`. It is always the rule's own guidance, so
    /// `"Standard fix"`; empty when the rule has no authored remediation.
    fix_type: String,
    /// Where the convention came from (observed, set by the reviewer), in the words of the
    /// convention model design, section 7.
    #[serde(skip)]
    standard_note: String,
    /// Where the convention came from, as the payload states it. Not exported.
    #[serde(skip)]
    standard_source: Option<camerata_api_types::audit::StandardSource>,
    /// What `deviating_sites` counts, for the PDF's sum over several rules. Not exported.
    #[serde(skip)]
    departing: Departing,
}

/// Where a rule is departed from: the list "found" of its departures, and how many more places its
/// rows name without saying where.
#[derive(Default)]
struct Departing {
    places: Vec<crate::onboard::SitePlace>,
    more: usize,
}

impl Departing {
    fn of(group: &[&FindingRow]) -> Self {
        use crate::review_tree::{place_list, Listed};
        let mut places = place_list(group.iter().map(|r| &r.places), Listed::Found);
        // A row with no file is in `more`.
        places.retain(|(_, path, ..)| !path.is_empty());
        Self {
            places,
            more: group.iter().map(|r| r.more_places).sum(),
        }
    }

    /// Several rules as one: a line that departs from two conventions is one place.
    fn of_all<'a>(all: impl Iterator<Item = &'a Self> + Clone) -> Self {
        Self {
            places: crate::review_tree::distinct_places(
                all.clone().flat_map(|d| d.places.iter().cloned()),
            ),
            more: all.map(|d| d.more).sum(),
        }
    }

    fn number(&self) -> usize {
        self.places.len() + self.more
    }
}

/// The open departures among `rows` by rule and, in a project of several repos, by service: the
/// counts in the payload are per assessed service, and one service's convention is not another's.
fn departures_by_rule<'a>(
    rows: impl IntoIterator<Item = &'a FindingRow>,
) -> BTreeMap<(String, String), Vec<&'a FindingRow>> {
    let mut by_rule: BTreeMap<_, Vec<&FindingRow>> = BTreeMap::new();
    for row in rows {
        if !row.is_fp && matches!(row.kind.0, Some(FindingKind::Deviation(_))) {
            by_rule.entry(departs_from(row)).or_default().push(row);
        }
    }
    by_rule
}

/// The rule and service of a departure, as [`departures_by_rule`] groups it.
fn departs_from(row: &FindingRow) -> (String, String) {
    let repo = if row.multi_repo {
        row.repo.as_str()
    } else {
        ""
    };
    (row.rule_id.clone(), repo.to_string())
}

/// Put the number of places that depart on every departure, for the machine files that repeat it.
fn restate_the_places_departing(rows: &mut [FindingRow]) {
    let numbers: BTreeMap<_, usize> = departures_by_rule(rows.iter())
        .into_iter()
        .map(|(rule, group)| (rule, Departing::of(&group).number()))
        .collect();
    for row in rows {
        let rule = departs_from(row);
        let number = numbers.get(&rule).copied().unwrap_or(0);
        match &mut row.kind.0 {
            Some(FindingKind::Deviation(d)) => d.deviating_sites = number,
            // The text of a convention is written before anybody departs from it.
            Some(FindingKind::ConventionObserved(_)) if number > 0 => {
                row.places_departing = number;
                row.headline = crate::conventions::with_departures(&row.headline, 0);
                row.detail = crate::conventions::with_departures(&row.detail, number);
            }
            _ => {}
        }
    }
}

/// Group the Deviation rows by rule into the `Deviations` sheet's rows. Sorted worst-severity
/// first, then most-deviating-sites, then rule id, so the sheet is deterministic and diffable.
fn build_deviation_groups(
    rows: &[&FindingRow],
    report: Option<&ScanReport>,
    corpus: Option<&camerata_rules::RuleSet>,
) -> Vec<DeviationGroupRow> {
    // A group of a project with one repo names none ([`departs_from`]).
    let records = |rule: &str, repo: &str| -> Vec<&camerata_api_types::audit::RuleConvention> {
        let all = report.iter().flat_map(|report| &report.conventions);
        all.filter(|c| c.rule_id.eq_ignore_ascii_case(rule))
            .filter(|c| repo.is_empty() || c.repo == repo)
            .collect()
    };
    let done_another_way = |rule: &str, repo: &str| -> usize {
        let findings = report.map_or(&[][..], |report| &report.findings);
        let records = records(rule, repo).into_iter();
        records
            .map(|c| crate::conventions::places_done_another_way(c, findings))
            .sum()
    };
    let mut out: Vec<DeviationGroupRow> = departures_by_rule(rows.iter().copied())
        .into_iter()
        .map(|((rule_id, repo), group)| {
            let mut assessed_sites: Option<usize> = None;
            let mut convention_label = String::new();
            let mut source = None;
            let mut differs: Option<String> = None;
            let mut following: Option<usize> = None;
            for row in &group {
                if let Some(FindingKind::Deviation(d)) = &row.kind.0 {
                    source = source.or(d.standard_source);
                    following = following.or(d.following_sites);
                    if differs.is_none() {
                        differs = d.differs_from_default.clone();
                    }
                    if assessed_sites.is_none() {
                        assessed_sites = d.assessed_sites;
                    }
                    if convention_label.is_empty() {
                        convention_label = d.convention_label.clone();
                    }
                }
            }
            let departing = Departing::of(&group);
            let locations = place_labels(&group, &departing.places);
            let worst_severity = worst_severity_label(&group);
            let recommended_fix = group.iter().find_map(|r| r.fix.clone()).unwrap_or_default();
            let fix_type = if recommended_fix.is_empty() {
                String::new()
            } else {
                crate::report_export::STANDARD_FIX_LABEL.to_string()
            };
            let deviating_sites = departing.number();
            let counted_earlier = records(&rule_id, &repo).iter().any(|c| c.counted_earlier);
            let note = standard_note(
                counted_earlier,
                source,
                &convention_label,
                deviating_sites,
                done_another_way(&rule_id, &repo),
                assessed_sites.map(|a| a.max(deviating_sites)),
                following,
                differs.as_deref(),
            );
            DeviationGroupRow {
                standard_note: note,
                standard_source: source,
                departing,
                repo,
                category: group[0].category.clone(),
                rule_title: rule_title(&rule_id, corpus),
                rule_id,
                convention_label,
                deviating_sites,
                // R1-3: the denominator is never below the numerator ("4 of 3 sites" came from
                // a first row that counted 3 while the sheet lists 4). `None` stays "not
                // counted".
                assessed_sites: assessed_sites.map(|a| a.max(deviating_sites)),
                worst_severity,
                locations,
                recommended_fix,
                fix_type,
            }
        })
        .collect();

    out.sort_by(|a, b| {
        (
            severity_rank(&a.worst_severity.to_ascii_lowercase()),
            std::cmp::Reverse(a.deviating_sites),
            &a.rule_id,
            &a.repo,
        )
            .cmp(&(
                severity_rank(&b.worst_severity.to_ascii_lowercase()),
                std::cmp::Reverse(b.deviating_sites),
                &b.rule_id,
                &b.repo,
            ))
    });
    out
}

/// The Your conventions sheet's "How consistently" cell for a convention the code follows, and
/// for a rule with no convention adopted. The sheet prints no kind tag (`convention_observed` is
/// our taxonomy, not the client's vocabulary), so these two plain-language cells are the only
/// kind marker on its rows. The writer and the release gate's count reconciliation both read
/// them from here, so the gate counts exactly the cells written.
pub(crate) const CONVENTION_STATUS_FOLLOWED: &str = "Followed consistently, no exceptions found";
/// A convention with no departure, while some of the places checked follow another option.
pub(crate) const CONVENTION_STATUS_FOLLOWED_MOSTLY: &str =
    "Followed, with some places done another way";
/// A convention from which places depart: each of them is on the Departures sheet, so this row
/// never says that there is no exception.
pub(crate) const CONVENTION_STATUS_WITH_EXCEPTIONS: &str =
    "Followed, with the exceptions listed on the Departures sheet";
pub(crate) const CONVENTION_STATUS_NONE_ADOPTED: &str = "No single convention adopted";
/// A convention the reviewer set (convention model design, section 7), followed with no exception.
pub(crate) const CONVENTION_STATUS_SET_BY_REVIEWER: &str =
    "Set by the reviewer, no exceptions found";
/// A rule the reviewer left to the client: every option is listed and none is marked.
pub(crate) const CONVENTION_STATUS_OPEN_QUESTION: &str = "Open question: left to you to decide";

/// "N place(s)" with the right number word.
fn n_places(n: usize) -> String {
    if n == 1 {
        "1 place".to_string()
    } else {
        format!("{n} places")
    }
}

/// The sentence a Departures row states about where its convention came from (section 7). `others`
/// are the places with another accepted way and no row
/// ([`crate::conventions::places_done_another_way`]). `counted_earlier`: a rescan kept counts that
/// can be too high, so they are given as the earlier inspection's.
#[allow(clippy::too_many_arguments)]
fn standard_note(
    counted_earlier: bool,
    source: Option<camerata_api_types::audit::StandardSource>,
    label: &str,
    departing: usize,
    others: usize,
    assessed: Option<usize>,
    following: Option<usize>,
    differs: Option<&str>,
) -> String {
    use camerata_api_types::audit::StandardSource;
    let departs = if departing == 1 {
        "1 place departs.".to_string()
    } else {
        format!("{departing} places depart.")
    };
    // Under a standard that nobody chose, a place that uses another way the rule accepts has no row
    // of its own, so it is not among the departures: say that it is there.
    let others = match others {
        0 => String::new(),
        1 if counted_earlier => {
            " 1 more place did it another way in the earlier inspection.".to_string()
        }
        n if counted_earlier => {
            format!(" {n} more places did it another way in the earlier inspection.")
        }
        1 => " 1 more place does it another way.".to_string(),
        n => format!(" {n} more places do it another way."),
    };
    match source {
        Some(StandardSource::Reviewer) => {
            format!("Convention set by the reviewer: {label}. {departs}")
        }
        Some(StandardSource::RuleDefault) => {
            format!("Convention taken from the rule's default: {label}. {departs}{others}")
        }
        Some(StandardSource::EarlierChoice) => {
            format!(
                "Convention taken from the option your project chose earlier: {label}. {departs}"
            )
        }
        Some(StandardSource::MostCommon) => {
            format!(
                "Convention taken from the option most places follow: {label}. {departs}{others}"
            )
        }
        _ => {
            // "N of M" counts the places of the standard's own option: a place of a third option,
            // or of the rule's default while the standard is only observed, does not follow it.
            let follow = match (following, assessed) {
                // The places that depart are not always among those counted, and "7 of 7 places
                // follow it. 1 place departs." reads as a contradiction.
                (Some(n), Some(m)) if n + departing > m => {
                    format!("Observed in your code at {}.", n_places(n))
                }
                (Some(n), Some(m)) => {
                    format!("Observed in your code: {n} of {m} places follow it.")
                }
                _ if counted_earlier => {
                    "Observed in your code in the earlier inspection.".to_string()
                }
                _ => "Observed in your code.".to_string(),
            };
            let differs = differs
                .map(|d| format!(" Differs from the rule's default: {d}."))
                .unwrap_or_default();
            format!("{follow} {departs}{differs}")
        }
    }
}

/// "Your conventions" as the PDF states it: how many conventions the code follows consistently,
/// where it has settled on none, and where it departs from the ones it follows. Counts and a few
/// short lines; the rows are on the Your conventions and Departures sheets.
pub(crate) fn pdf_conventions_of(
    rows: &[FindingRow],
    corpus: Option<&camerata_rules::RuleSet>,
) -> crate::report_export::ConventionsSummaryJson {
    use crate::report_export::PDF_MAX_DEPARTURES;
    let live: Vec<&FindingRow> = rows.iter().filter(|r| !r.is_fp).collect();
    let conventions: Vec<&FindingRow> = live
        .iter()
        .copied()
        .filter(|r| kind_sheet(r) == KindSheet::Conventions)
        .collect();
    let others: Vec<&FindingRow> = live
        .iter()
        .copied()
        .filter(|r| kind_sheet(r) == KindSheet::Findings)
        .collect();
    let convention_rows = build_convention_rows(&conventions, corpus);
    let departures = build_deviation_groups(&others, None, corpus);
    let of_status = |wanted: &dyn Fn(&str) -> bool| -> Vec<&ConventionRow> {
        convention_rows
            .iter()
            .filter(|c| c.rank == 0 && wanted(&c.status))
            .collect()
    };
    let mostly = of_status(&|s| s == CONVENTION_STATUS_FOLLOWED_MOSTLY);
    let excepted = of_status(&|s| s == CONVENTION_STATUS_WITH_EXCEPTIONS);
    let followed = of_status(&|s| {
        s != CONVENTION_STATUS_FOLLOWED_MOSTLY && s != CONVENTION_STATUS_WITH_EXCEPTIONS
    });
    let open_questions = convention_rows.iter().filter(|c| c.open_question).count();
    let none_adopted =
        convention_rows.len() - followed.len() - mostly.len() - excepted.len() - open_questions;
    let areas = |names: Vec<&str>| -> usize {
        names
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    };
    let word = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let conventions_line = |rows: &[&ConventionRow], how: &str| -> String {
        if rows.is_empty() {
            return String::new();
        }
        format!(
            "{} {how}, in {}.",
            word(rows.len(), "convention", "conventions"),
            word(
                areas(rows.iter().map(|c| c.category.as_str()).collect()),
                "area",
                "areas"
            )
        )
    };
    let followed_line = [
        conventions_line(&followed, "followed consistently"),
        conventions_line(&mostly, "followed with some places done another way"),
        conventions_line(&excepted, "followed with exceptions"),
    ]
    .into_iter()
    .filter(|l| !l.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    let split_line = if none_adopted == 0 {
        String::new()
    } else {
        format!(
            "{} where your code has settled on no single habit.",
            word(none_adopted, "rule", "rules")
        )
    };
    let open_line = if open_questions == 0 {
        String::new()
    } else {
        format!(
            "{} left for you to decide.",
            word(open_questions, "open question", "open questions")
        )
    };
    let none_adopted_line = [split_line, open_line]
        .into_iter()
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    // Departures from a convention the code mostly follows, and from one the reviewer set (the
    // convention model's wording, section 7), each counted on its own.
    let by_reviewer = |d: &&DeviationGroupRow| {
        d.standard_source == Some(camerata_api_types::audit::StandardSource::Reviewer)
    };
    let departure_line = |group: Vec<&DeviationGroupRow>, from: &str| -> String {
        if group.is_empty() {
            return String::new();
        }
        let places = Departing::of_all(group.iter().map(|d| &d.departing)).number();
        format!(
            "{} from {from}, in {} ({}).",
            word(group.len(), "departure", "departures"),
            word(
                areas(group.iter().map(|d| d.category.as_str()).collect()),
                "area",
                "areas"
            ),
            vocabulary::places_count(places)
        )
    };
    let departures_line = [
        departure_line(
            departures.iter().filter(|d| !by_reviewer(d)).collect(),
            "a convention your code mostly follows",
        ),
        departure_line(
            departures.iter().filter(by_reviewer).collect(),
            "a convention set by the reviewer",
        ),
    ]
    .into_iter()
    .filter(|l| !l.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    let lines: Vec<String> = departures
        .iter()
        .take(PDF_MAX_DEPARTURES)
        .map(|d| {
            let named = if d.convention_label.is_empty() {
                d.rule_title.clone()
            } else {
                d.convention_label.clone()
            };
            let places = match d.assessed_sites {
                Some(of) => format!("{} of {of} places", d.deviating_sites),
                None => vocabulary::places_count(d.deviating_sites),
            };
            format!("{}: {named} ({places})", d.category)
        })
        .collect();
    let more_line = if departures.len() > PDF_MAX_DEPARTURES {
        vocabulary::more_in_sheet(
            departures.len() - PDF_MAX_DEPARTURES,
            vocabulary::DEPARTURES,
        )
    } else {
        String::new()
    };
    crate::report_export::ConventionsSummaryJson {
        any: !followed_line.is_empty()
            || !none_adopted_line.is_empty()
            || !departures_line.is_empty(),
        followed_line,
        none_adopted_line,
        departures_line,
        departures: lines,
        more_line,
    }
}

/// One row of the `Conventions` sheet — the derived decision set (A5.5). A shipped
/// deliverable: the audit derives the client's conventions and this is the sheet those
/// conventions are read off, so it answers "what does our codebase already do well and
/// consistently" and "where have we never decided" in the same table.
#[derive(Serialize)]
struct ConventionRow {
    /// The Row id of the row, for the links from All source rows. Not exported.
    #[serde(skip)]
    place_id: String,
    /// 0 = a convention IS followed (everywhere, or with other places), 1 = none adopted. Sorts the "doing well"
    /// block first, because that is this sheet's headline job.
    #[serde(skip)]
    rank: u8,
    /// The reviewer left the rule to the client: an open question, not a split.
    #[serde(skip)]
    open_question: bool,
    /// The service this convention is about, set only when the project has several repos: a
    /// convention one service follows is not stated for another.
    #[serde(skip_serializing_if = "String::is_empty")]
    repo: String,
    category: String,
    rule_title: String,
    rule_id: String,
    /// Plain-language state, never a wire tag (`convention_observed` is our taxonomy, not the
    /// client's vocabulary).
    status: String,
    /// The convention followed, or blank when none has been adopted.
    convention_label: String,
    /// For "no convention adopted": the authored options the codebase was actually seen
    /// using, with per-option site counts where the producer counted them. Blank when the
    /// producer established the split without enumerating it (the Detail cell explains).
    patterns_in_use: String,
    /// The row's own client-facing headline, verbatim. Load-bearing for artifact parity: the
    /// self-measurement harness requires every exported row's headline to appear in the
    /// workbook, so moving these rows off the findings sheet obliges this column to exist.
    headline: String,
    detail: String,
    /// What the reviewer decided about the convention, or that nobody did.
    decision: String,
    sites: usize,
    also_found_at: String,
    /// The same sites as `also_found_at`, one per entry, so the workbook can cap the cell and
    /// point at the Sites sheet while `conventions.json` keeps the whole list.
    #[serde(skip)]
    also_found_items: Vec<String>,
}

/// How many places the convention's row speaks about: the places checked when somebody counted
/// them, and never fewer than the row names.
fn places_looked_at(row: &FindingRow) -> usize {
    let counted = match &row.kind.0 {
        Some(FindingKind::ConventionObserved(c)) => c.checked_places,
        Some(FindingKind::NoConvention(n)) => n
            .observed_options
            .iter()
            .map(|o| o.sites)
            .sum::<Option<usize>>(),
        _ => None,
    };
    counted.unwrap_or(0).max(row.site_count)
}

fn build_convention_rows(
    rows: &[&FindingRow],
    corpus: Option<&camerata_rules::RuleSet>,
) -> Vec<ConventionRow> {
    let mut out: Vec<ConventionRow> = rows
        .iter()
        .filter_map(|row| {
            let (rank, status, convention_label, patterns_in_use) = match &row.kind.0 {
                Some(FindingKind::ConventionObserved(c)) => (
                    0u8,
                    if row.places_departing > 0 {
                        CONVENTION_STATUS_WITH_EXCEPTIONS.to_string()
                    } else if c.other_places + c.open_places > 0 {
                        CONVENTION_STATUS_FOLLOWED_MOSTLY.to_string()
                    } else if c.standard_source
                        == Some(camerata_api_types::audit::StandardSource::Reviewer)
                    {
                        CONVENTION_STATUS_SET_BY_REVIEWER.to_string()
                    } else {
                        CONVENTION_STATUS_FOLLOWED.to_string()
                    },
                    match &c.differs_from_default {
                        Some(d) => format!(
                            "{}\nDiffers from the rule's default: {d}.",
                            c.convention_label
                        ),
                        None => c.convention_label.clone(),
                    },
                    String::new(),
                ),
                Some(FindingKind::NoConvention(n)) => {
                    let usage = |o: &camerata_api_types::audit::ObservedOptionUsage| match o.sites {
                        Some(1) => format!("{} (1 place)", o.label),
                        Some(n) => format!("{} ({n} places)", o.label),
                        None => o.label.clone(),
                    };
                    if n.left_to_client {
                        // Every option of the rule from the corpus, none marked.
                        let from_corpus: Vec<String> = corpus
                            .and_then(|c| c.get_by_id(&row.rule_id))
                            .map(|r| {
                                r.options
                                    .iter()
                                    .map(|o| {
                                        let places = n
                                            .observed_options
                                            .iter()
                                            .find(|u| u.option_id == o.id)
                                            .and_then(|u| u.sites)
                                            .map(n_places)
                                            .unwrap_or_default();
                                        format!(
                                            "{}: {} Why: {} {}",
                                            o.label,
                                            o.directive.trim(),
                                            o.why.trim(),
                                            if places.is_empty() {
                                                String::new()
                                            } else {
                                                format!("({places})")
                                            }
                                        )
                                        .trim_end()
                                        .to_string()
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let lines = if from_corpus.is_empty() {
                            n.observed_options.iter().map(usage).collect()
                        } else {
                            from_corpus
                        };
                        (
                            1u8,
                            CONVENTION_STATUS_OPEN_QUESTION.to_string(),
                            String::new(),
                            lines.join("\n"),
                        )
                    } else {
                        (
                            1u8,
                            CONVENTION_STATUS_NONE_ADOPTED.to_string(),
                            String::new(),
                            n.observed_options
                                .iter()
                                .map(usage)
                                .collect::<Vec<_>>()
                                .join("\n"),
                        )
                    }
                }
                _ => return None,
            };
            let also_found_items: Vec<String> = site_locations(row)
                .into_iter()
                .skip(1)
                .chain(flagged_here_notes(row))
                .collect();
            Some(ConventionRow {
                rank,
                open_question: status == CONVENTION_STATUS_OPEN_QUESTION,
                repo: if row.multi_repo {
                    row.repo.clone()
                } else {
                    String::new()
                },
                category: row.category.clone(),
                rule_title: rule_title(&row.rule_id, corpus),
                rule_id: row.rule_id.clone(),
                place_id: row.facts.site_id.clone(),
                status,
                convention_label,
                patterns_in_use,
                headline: row.headline.clone(),
                detail: row.detail.clone(),
                decision: sheets::decision_cell(row),
                sites: places_looked_at(row),
                also_found_at: also_found_items.join("\n"),
                also_found_items,
            })
        })
        .collect();
    out.sort_by(|a, b| {
        (a.rank, &a.category, &a.rule_title, &a.rule_id, &a.repo).cmp(&(
            b.rank,
            &b.category,
            &b.rule_title,
            &b.rule_id,
            &b.repo,
        ))
    });
    out
}

/// One row of the Coverage sheet's "could not complete" section — a [`FindingKind::
/// NotAssessed`] row. Honesty, not a finding: a rule that was armed and could not be
/// evaluated must be distinguishable from one that was assessed and found clean.
#[derive(Serialize)]
struct NotAssessedRow {
    /// The Row id of the row, for the links from All source rows. Not exported.
    #[serde(skip)]
    place_id: String,
    /// The service the row is about, set only when the project has several repos (the same
    /// column `deviations` and `conventions` carry): a rule not assessed in one service says
    /// nothing about another.
    #[serde(skip_serializing_if = "String::is_empty")]
    repo: String,
    rule_title: String,
    rule_id: String,
    /// The structured reason in client language. The payload's `reason_detail` is the
    /// PRODUCER's verbatim diagnostic ("eslint exited 2") and is deliberately NOT rendered —
    /// G3: a client-facing coverage statement is a concise sentence, never an internal
    /// diagnostic dump. The machine-readable reason and detail both reach `json/inspection.json`.
    why: String,
    /// The row's own client-facing headline, verbatim (parity — see [`ConventionRow`]).
    headline: String,
    detail: String,
}

/// The client-facing sentence for each structured non-assessment reason. Never the wire tag:
/// `pass_failed` names an internal pipeline stage, which is exactly the vocabulary that must
/// not reach a client's cell.
fn not_assessed_reason_label(reason: NotAssessedReason, multi_repo: bool) -> &'static str {
    if multi_repo && reason == NotAssessedReason::NoFilesMatched {
        return "No files in this service were in scope for it";
    }
    match reason {
        NotAssessedReason::PassFailed => "This check did not complete during the inspection",
        NotAssessedReason::NoFilesMatched => "No files in this codebase were in scope for it",
        NotAssessedReason::ToolFailed => "An external analysis tool it depends on could not run",
        NotAssessedReason::ModelDeclined => "The inspection reached no judgement on it",
    }
}

fn build_not_assessed_rows(
    rows: &[&FindingRow],
    corpus: Option<&camerata_rules::RuleSet>,
) -> Vec<NotAssessedRow> {
    let mut out: Vec<NotAssessedRow> = rows
        .iter()
        .filter_map(|row| match &row.kind.0 {
            Some(FindingKind::NotAssessed(na)) => Some(NotAssessedRow {
                repo: if row.multi_repo {
                    row.repo.clone()
                } else {
                    String::new()
                },
                rule_title: rule_title(&row.rule_id, corpus),
                rule_id: row.rule_id.clone(),
                place_id: row.facts.site_id.clone(),
                why: not_assessed_reason_label(na.reason, row.multi_repo).to_string(),
                headline: row.headline.clone(),
                detail: row.detail.clone(),
            }),
            _ => None,
        })
        .collect();
    out.sort_by(|a, b| {
        (&a.rule_title, &a.rule_id, &a.repo).cmp(&(&b.rule_title, &b.rule_id, &b.repo))
    });
    out
}

fn build_coverage_rows(
    reviewed: &ReviewedReport,
    rows: &[FindingRow],
    corpus: Option<&camerata_rules::RuleSet>,
) -> Vec<CoverageRow> {
    use crate::onboard::patterns_matrix::RuleRows;
    use crate::report_export::rule_results::RuleResult;
    let report = reviewed.report();
    let dispositions = reviewed.dispositions();
    let areas = scorecard::RuleAreas::of(rows, corpus);
    let fits = crate::rule_fit::fits_of(report.ledger.rule_fit());
    let ruled_out =
        |f: &crate::onboard::Finding| crate::report_export::is_ruled_out(dispositions, f);
    let outcomes = reviewed.rule_outcomes();
    let ways_checked = crate::report_export::how_checked::ways_checked(report);
    report
        .provenance
        .audited_rule_ids
        .iter()
        .map(|rid| {
            let title = rule_title(rid, corpus);
            let category = areas.area(rid);
            let citation = resolve_citation(rid, None, corpus);
            // W7 (C6), #1772: the places with an open problem, counted once for every file
            // (`RuleRows::places`): the rule's own rows, the sites a merge folded into another row
            // and the rows that carry the rule, so a rule that fired never reads clean.
            // A report with no ledger has only its rows to go by.
            let outcome = outcomes.get(rid);
            let places = outcome.map_or_else(
                || RuleRows::of(report, rid, &fits, &ruled_out).places(),
                |o| o.places,
            );
            // Where the rule has no problem, the conventions it was seen as: a rule with one is
            // never shown as clean. Beside a problem a convention is no place (#1772), and a row
            // that says the check could not be completed never is.
            let conventions = || {
                rows.iter()
                    .filter(|r| !r.is_fp && (&r.rule_id == rid || r.counted_rule_id() == rid))
                    .filter(|r| kind_sheet(r) == KindSheet::Conventions)
                    .count()
            };
            let findings_count = if places > 0 { places } else { conventions() };
            let could_not_finish = || {
                rows.iter().any(|r| {
                    !r.is_fp
                        && &r.rule_id == rid
                        && matches!(r.kind.0, Some(FindingKind::NotAssessed(_)))
                })
            };
            let by_repo = outcome
                .filter(|_| report.repos.len() > 1)
                .into_iter()
                .flat_map(|o| &o.by_repo)
                .map(|r| {
                    let mut result = r
                        .why_not_clean()
                        .unwrap_or_else(|| crate::report_export::pattern_cell_label(&r.state));
                    if r.gap && matches!(r.state, crate::scan_ledger::CellState::Violated { .. }) {
                        result.push_str(", not fully checked");
                    }
                    CoverageRepoCell {
                        repo: r.repo.clone(),
                        result,
                    }
                })
                .collect();
            let why_not_clean = outcome
                .filter(|o| o.result == RuleResult::NotShownClean && report.repos.len() == 1)
                .and_then(|o| o.by_repo.iter().find_map(|r| r.why_not_clean()));
            CoverageRow {
                rule_id: rid.clone(),
                title,
                category,
                citation_kind: citation.kind,
                citation_label: citation.label,
                findings_count,
                // A report with no ledger has only its findings to go by.
                result: outcome.map_or(
                    if findings_count > 0 {
                        RuleResult::Found
                    } else if could_not_finish() {
                        RuleResult::NotChecked
                    } else {
                        RuleResult::Clean
                    },
                    |o| o.result,
                ),
                not_fully_checked: outcome.is_some_and(|o| o.gap),
                how_checked: ways_checked.label(
                    rid,
                    rows.iter()
                        .filter(|r| {
                            !r.is_fp && (&r.rule_id == rid || r.counted_rule_id() == rid.as_str())
                        })
                        .map(|r| r.provenance.as_str()),
                ),
                by_repo,
                why_not_clean,
            }
        })
        .collect()
}

// ── Formats (built once, reused everywhere — no ad-hoc `Format::new()` at call sites) ──

/// Every [`Format`] this module produces goes through one of these methods, so the theme
/// (colors, fonts, alignment) stays consistent across every sheet instead of drifting
/// call-site by call-site.
struct Formats {
    header: Format,
    title: Format,
    section_title: Format,
    bold: Format,
    /// The INTERNAL INCOMPLETE line of an internal export of a run that did not complete
    /// ([`crate::report_export::internal_incomplete_marking`]): printed in the first row of every
    /// sheet, above everything else (PO ruling on #582). `None` for every other workbook, whose
    /// sheets are unchanged.
    marking: Option<String>,
}

impl Formats {
    fn new() -> Self {
        Formats {
            header: Format::new()
                .set_bold()
                .set_font_color("#FFFFFF")
                .set_background_color("#1F2937")
                .set_font_size(11)
                .set_align(FormatAlign::VerticalCenter),
            title: Format::new().set_bold().set_font_size(14),
            section_title: Format::new()
                .set_bold()
                .set_font_size(11)
                .set_font_color("#1F2937"),
            bold: Format::new().set_bold(),
            marking: None,
        }
    }

    /// The marking line's own look: bold and red, as on the PDF's cover.
    fn marking_format() -> Format {
        Format::new().set_bold().set_font_color("#B00020")
    }

    /// The rows the marking takes above a sheet's own first row: one, or none.
    fn marking_rows(&self) -> u32 {
        u32::from(self.marking.is_some())
    }

    /// The Severity cell's own direct color (critical/high/medium/low), applied at write
    /// time rather than as a conditional-formatting rule — the value set is closed, so a
    /// direct format survives every viewer identically (design doc §3 rationale).
    fn severity_cell(&self, sev: &str) -> Format {
        let (bg, fg): (&str, &str) = match sev {
            "critical" => ("#B91C1C", "#FFFFFF"),
            "high" => ("#EA580C", "#FFFFFF"),
            "medium" => ("#FCD34D", "#000000"),
            _ => ("#E5E7EB", "#000000"),
        };
        Format::new()
            .set_background_color(bg)
            .set_font_color(fg)
            .set_bold()
            .set_align(FormatAlign::Center)
    }

    /// A generic data cell: optional row-tint background, optional wrap, optional monospace
    /// (the snippet column). Always vertically top-aligned per the design spec.
    fn cell(&self, bg: Option<&str>, wrap: bool, mono: bool) -> Format {
        let mut f = Format::new().set_align(FormatAlign::Top);
        if let Some(bg) = bg {
            f = f.set_background_color(bg);
        }
        if wrap {
            f = f.set_text_wrap();
        }
        if mono {
            f = f.set_font_name("Courier New").set_font_size(9);
        }
        f
    }
}

/// Why a row waits for a reviewer's decision before a client may receive it: the M5 evidence
/// mark and the M4 junk mark. Empty for a row neither holds.
fn held_reasons(f: &crate::onboard::Finding) -> String {
    let mut reasons: Vec<String> = Vec::new();
    if let Some(why) = f
        .captures
        .get(crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE)
    {
        reasons.push(format!("evidence not verified: {why}"));
    }
    if let Some(why) = f.captures.get(crate::junk_finding::JUNK_CONTENT_CAPTURE) {
        reasons.push(format!("junk text: {why}"));
    }
    if f.captures
        .contains_key(crate::engine_discard::ENGINE_RESTORED_CAPTURE)
    {
        reasons.push("put back by the reviewer after the engine threw it out".to_string());
    }
    if let Some(note) = f
        .captures
        .get(crate::report_export::unfold::UNFOLDED_FROM_CAPTURE)
    {
        reasons.push(note.clone());
    }
    reasons.join("; ")
}

/// One concise, client-facing line summarising what this inspection actually checked (G3:
/// "coverage IS client-facing, but concise and useful, not exhaustive. A one-line summary,
/// written for a client, never an internal diagnostic dump"). The per-rule table below it is
/// the audit trail — the xlsx is the detail surface, where a missing row is a fault — but a
/// client should not have to count 400 rows to learn what happened.
///
/// Only a rule the ledger shows as checked is called checked; the rest are counted for what they
/// are, so the line never says that a rule which did not run came back clean.
fn coverage_summary_line(
    tally: crate::report_export::rule_results::ResultTally,
    multi_repo: bool,
) -> String {
    let subject = if multi_repo {
        "these services"
    } else {
        "this codebase"
    };
    let total = tally.checked;
    let with_findings = tally.found;
    let clean = tally.clean;
    let not_shown = total - with_findings - clean;
    let rules = if total == 1 { "rule" } else { "rules" };
    // Branched rather than one template, because the degenerate cases are the ones a client
    // actually sees on a healthy codebase, and "0 found something to look at; the other 3
    // were checked and found clean" is the sentence a template produces and a human never
    // would. Caught by reading the rendered sheet, not by a test.
    let mut line = if total == 0 {
        "No rules were recorded as checked for this inspection.".to_string()
    } else if not_shown > 0 {
        format!(
            "We checked {total} {rules} against {subject}. {with_findings} found something to look \
             at, {clean} came back clean and {not_shown} had nothing to report and {} not counted \
             as clean.",
            if not_shown == 1 { "is" } else { "are" }
        )
    } else if with_findings == 0 {
        format!("We checked {total} {rules} against {subject}; every one came back clean.")
    } else if clean == 0 {
        format!(
            "We checked {total} {rules} against {subject}, and every one found something \
             to look at."
        )
    } else {
        format!(
            "We checked {total} {rules} against {subject}. {with_findings} found something \
             to look at; the other {clean} {} checked and found clean.",
            if clean == 1 { "was" } else { "were" }
        )
    };
    if tally.found_with_gap > 0 {
        // Those rules are in the first sentence already, so this one never says "a further".
        let (rules, are) = if tally.with_gap == 1 {
            ("rule", "is")
        } else {
            ("rules", "are")
        };
        let them = if tally.with_gap == 1 {
            "it".to_string()
        } else {
            format!("{} of them", tally.found_with_gap)
        };
        line.push_str(&format!(
            " {} {rules} could not be fully checked in this inspection and {are} named on the Not \
             checked sheet, with the reason; {them} also found something.",
            tally.with_gap
        ));
    } else if tally.with_gap > 0 {
        line.push_str(&format!(
            " A further {} could not be fully checked in this inspection and {} named on the Not \
             checked sheet, with the reason.",
            tally.with_gap,
            if tally.with_gap == 1 { "is" } else { "are" }
        ));
    }
    if tally.nothing_to_check > 0 {
        line.push_str(&format!(
            " {} had nothing to check here.",
            tally.nothing_to_check
        ));
    }
    line
}

/// The kinds the All problems sheet lists one row per problem (`kind_sheet` routes the rest to
/// Your conventions and Not checked), so the gate compares that sheet with the JSON rows of
/// these kinds only.
pub(crate) const ALL_PROBLEMS_SHEET_KINDS: [&str; 3] = [
    "defect",
    "deviation",
    camerata_api_types::audit::UNSPECIFIED_KIND_TAG,
];

// ── Public entry point ──────────────────────────────────────────────────────────────

/// Build the complete Excel workbook from a completed scan + the client's triage
/// dispositions + the (optional, best-effort) rule corpus: the Excel sibling of
/// [`crate::report_export::build_report_json`]. Pure aside from the in-memory
/// `rust_xlsxwriter` buffer; fully unit-testable.
///
/// The sheets are the vocabulary's ([`vocabulary::SHEETS`]), in its reading order; the fold map
/// from the old sheets is in [`sheets`]. Every table goes through one writer
/// ([`tables::write_table`]), so every table has the same shape.
pub fn build_workbook(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    opts: &ReportOptions,
) -> anyhow::Result<Vec<u8>> {
    let counts = crate::report_export::report_counts(reviewed, corpus, opts);
    build_workbook_with_counts(reviewed, corpus, opts, &counts)
}

/// [`build_workbook`] with the package's counts worked out once by the caller. Start here and
/// the scorecard print the object's numbers; the release gate holds each sheet's rows to them.
pub fn build_workbook_with_counts(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    opts: &ReportOptions,
    report_counts: &crate::report_export::ReportCounts,
) -> anyhow::Result<Vec<u8>> {
    use vocabulary as v;
    let report = reviewed.report();
    let (rows, dep_rows) =
        partition_rows_for(reviewed, corpus, &opts.chosen_options, opts.internal);
    let multi_repo = report.repos.len() > 1;

    let live_rows: Vec<&FindingRow> = rows.iter().filter(|r| !r.is_fp).collect();
    let fp_rows: Vec<&FindingRow> = rows.iter().filter(|r| r.is_fp).collect();

    // Pass 3: the kind partition. `live_rows` stays the WHOLE non-FP set: the scorecard
    // reconciles against the PDF's and must keep counting every row. It is the SHEETS that
    // partition.
    let findings_rows: Vec<&FindingRow> = live_rows
        .iter()
        .copied()
        .filter(|r| kind_sheet(r) == KindSheet::Findings)
        .collect();
    let convention_sheet_rows: Vec<&FindingRow> = live_rows
        .iter()
        .copied()
        .filter(|r| kind_sheet(r) == KindSheet::Conventions)
        .collect();
    let coverage_kind_rows: Vec<&FindingRow> = live_rows
        .iter()
        .copied()
        .filter(|r| kind_sheet(r) == KindSheet::Coverage)
        .collect();
    let deviation_groups = build_deviation_groups(&findings_rows, Some(report), corpus);
    let convention_rows = build_convention_rows(&convention_sheet_rows, corpus);
    let not_assessed_rows = build_not_assessed_rows(&coverage_kind_rows, corpus);

    let tree_nodes = crate::report_export::tree_view::tree_view(reviewed, opts.internal);
    let decision_rows = crate::report_export::decisions_file::decision_rows(reviewed);
    // One row per fix with something to do, in plan order (design 3B item 2).
    let plan_rows = subgroups::in_plan_order(subgroups::fix_facts(
        reviewed, &rows, &dep_rows, corpus, false,
    ));
    let sorted_deps = sheets::sorted_deps(&dep_rows);
    let coverage_rows = build_coverage_rows(reviewed, &rows, corpus);
    let rules_applied_rows = build_rules_applied_rows(report, corpus);
    let mut tool_coverage_notes: Vec<ToolNote> =
        crate::report_export::tool_not_run::ToolLines::of(&report.failed_passes, &report.ledger)
            .print()
            .into_iter()
            .map(|text| ToolNote {
                kind: ToolNoteKind::DidNotRun,
                text,
            })
            .collect();
    tool_coverage_notes.extend(crate::report_export::tool_coverage_notes_for(
        report,
        &report.ledger,
    ));
    let dep_coverage_notes: Vec<String> = report
        .coverage_notes
        .iter()
        .filter(|n| n.tool == "osv-scanner")
        .map(|n| crate::dep_audit::client_note_text(n, report.repos.len()))
        .collect();
    let gaps = crate::report_export::coverage_gaps::CoverageGapsJson {
        rules_applied: crate::report_export::coverage_gaps::rules_applied(report, corpus),
        ..crate::report_export::coverage_gaps::coverage_gaps(report)
    };
    let patterns_json = crate::report_export::patterns_across_services_json(
        report,
        corpus,
        reviewed.dispositions(),
    );
    let engine_discards = if opts.internal {
        sheets::engine_discards(&report.discarded)
    } else {
        Vec::new()
    };

    // Where each problem sits on each sheet, so a link on one sheet can name a row of another.
    let mut lay = sheets::Layout::new(&rows, &plan_rows, &sorted_deps, opts.internal, multi_repo);
    for (i, c) in convention_rows.iter().enumerate() {
        lay.placement
            .entry(c.place_id.clone())
            .or_insert((v::YOUR_CONVENTIONS.to_string(), i as u32 + 1));
    }
    // The sheet's header stands below its fixed lines, so its rows do too.
    let not_checked_top = crate::report_export::OUTSIDE_THE_INSPECTION.len() as u32;
    for (i, n) in not_assessed_rows.iter().enumerate() {
        lay.placement
            .entry(n.place_id.clone())
            .or_insert((v::NOT_CHECKED.to_string(), not_checked_top + i as u32 + 1));
    }
    for (i, fp) in fp_rows.iter().enumerate() {
        lay.placement
            .entry(fp.facts.site_id.clone())
            .or_insert((v::RULED_OUT.to_string(), i as u32 + 1));
    }
    for (i, d) in sorted_deps.iter().enumerate() {
        lay.placement
            .entry(d.facts.site_id.clone())
            .or_insert((v::DEPENDENCIES.to_string(), i as u32 + 1));
    }

    // #490: the package by framework item, from All problems' own places.
    let framework_items = framework_items_sheet::items_of_layout(&lay);

    // Every table, in reading order.
    let mut tables: Vec<tables::Table> = vec![
        sheets::glossary_table(
            opts.internal,
            lay.framework_references,
            rows.iter().any(|r| r.check.is_some()),
            report_counts,
        ),
        sheets::tasks_table(&lay, subgroups::no_tree_note(reviewed)),
        sheets::fix_plan_table(&lay, subgroups::no_tree_note(reviewed)),
        sheets::all_problems_table(&lay),
        sheets::needs_a_decision_table(&lay),
        sheets::conventions_table(&convention_rows, &lay),
        sheets::departures_table(&deviation_groups, &lay),
        sheets::dependencies_table(
            &sorted_deps,
            crate::report_export::dependency_claim::empty_sheet_note(report),
            crate::report_export::audited_dependencies_note(
                report.ledger.audited_dependency_files(),
                report.repos.len() > 1,
            ),
        ),
        sheets::rules_checked_table(
            &coverage_rows,
            &rules_applied_rows,
            &gaps.rules_applied,
            &lay,
            corpus,
        ),
    ];
    if !framework_items.is_empty() {
        tables.push(framework_items_sheet::framework_items_table(
            &framework_items,
        ));
    }
    if let Some(patterns) = &patterns_json {
        tables.push(sheets::patterns_table(patterns));
    }
    tables.push(sheets::ruled_out_table(&fp_rows, &engine_discards));
    tables.push(sheets::not_checked_table(
        &sheets::NotChecked {
            not_assessed: &not_assessed_rows,
            rules_not_run: reviewed.rule_outcomes().listed(),
            tool_notes: &tool_coverage_notes,
            dependency_notes: &dep_coverage_notes,
            excluded_mechanical: &report.excluded_mechanical_rules,
            gaps: &gaps,
        },
        corpus,
    ));
    // Every source row, parents in the order of All problems first. A report with more rows than
    // one sheet holds continues on "All source rows (2)" rather than dropping any.
    // Each place's rows sit together: the row that stands for the place, then the rows behind it.
    let mut in_problems: HashSet<*const FindingRow> = HashSet::new();
    let mut parents: Vec<&FindingRow> = Vec::with_capacity(rows.len());
    for rep in &lay.problems {
        for member in lay
            .place_members
            .get(&rep.facts.site_id)
            .map_or(&[][..], Vec::as_slice)
        {
            if in_problems.insert(*member as *const FindingRow) {
                parents.push(member);
            }
        }
    }
    parents.extend(
        rows.iter()
            .filter(|r| !in_problems.contains(&(*r as *const FindingRow))),
    );
    let site_rows = build_site_rows(&parents, &dep_rows);
    let mut used_names: HashSet<String> = vocabulary::SHEETS
        .iter()
        .map(|s| s.name.to_string())
        .collect();
    let source_sheet_count = site_rows.len().div_ceil(SOURCE_ROWS_SHEET_MAX_ROWS).max(1);
    let source_names: Vec<String> = (0..source_sheet_count)
        .map(|i| {
            if i == 0 {
                v::ALL_SOURCE_ROWS.to_string()
            } else {
                sanitize_sheet_name(v::ALL_SOURCE_ROWS, &mut used_names)
            }
        })
        .collect();
    let source_tables = sheets::source_rows_tables(
        &site_rows,
        &lay,
        corpus,
        SOURCE_ROWS_SHEET_MAX_ROWS,
        &source_names,
    );
    let source_total = site_rows.len();
    tables.extend(source_tables);
    tables.push(review_sheets::decisions_table(&decision_rows));
    tables.push(review_sheets::grouped_table(
        &tree_nodes,
        &rows,
        &dep_rows,
        opts.internal,
    ));

    for table in &mut tables {
        table.leave_out_unused();
    }

    // What Start here says each sheet holds.
    let mut counts: Vec<(String, usize)> = vec![
        (v::START_HERE.to_string(), 0),
        (
            v::GLOSSARY.to_string(),
            // The Key terms diagram and the Key terms block first (each heading, each box and
            // each key term), then every term.
            sheets::key_terms_diagram_rows(report_counts).len()
                + sheets::key_term_rows().len()
                + v::GLOSSARY_ENTRIES.len()
                + if lay.framework_references {
                    v::FRAMEWORK_GLOSSARY_ENTRIES.len()
                } else {
                    0
                }
                + if opts.internal {
                    v::INTERNAL_GLOSSARY_ENTRIES.len()
                } else {
                    0
                },
        ),
    ];
    for t in tables.iter().skip(1) {
        if t.name.starts_with(v::ALL_SOURCE_ROWS) {
            if t.name == v::ALL_SOURCE_ROWS {
                counts.push((v::ALL_SOURCE_ROWS.to_string(), source_total));
            }
            continue;
        }
        // The sheets the counts object names print its number; the gate holds each sheet's rows
        // to it. The others print the rows of their table.
        let said = match t.name.as_str() {
            n if n == v::ALL_PROBLEMS => report_counts.problems.total,
            n if n == v::NEEDS_A_DECISION => report_counts.problems.needs_decision,
            n if n == v::FIX_PLAN => report_counts.fixes.to_do,
            n if n == v::TASKS => report_counts.tasks.total,
            n if n == v::DEPENDENCIES => report_counts.rows.dependency,
            n if n == v::YOUR_CONVENTIONS => report_counts.rows.convention,
            _ => t.rows.len(),
        };
        counts.push((t.name.clone(), said));
    }

    let mut wb = Workbook::new();
    // Reproducibility: pin the workbook's document properties to the SCAN time.
    // `rust_xlsxwriter`'s `DocProperties::default` stamps `ExcelDateTime::utc_now()` at second
    // precision and writes it to `docProps/core.xml` as BOTH `dcterms:created` and
    // `dcterms:modified`, so with nothing set, two exports of one report differed there: the
    // workbook half of the same "cannot prove two deliverables are the same report" problem as
    // the PDF's creation timestamp (see `report_export::compile_pdf`). It is also the more
    // honest metadata: a client inspecting the file's properties is asking when the audit ran.
    //
    // `ExcelDateTime::from_timestamp` rather than handing over the `chrono` value directly,
    // because `rust_xlsxwriter`'s optional `chrono` feature is not enabled for this crate.
    //
    // Left at the library default when provenance carries no parseable instant: that path is
    // non-reproducible by construction, exactly as `generated_at_label` documents.
    if let Some(scan_time) = crate::report_export::scan_instant(&report.provenance) {
        if let Ok(created) = rust_xlsxwriter::ExcelDateTime::from_timestamp(scan_time.timestamp()) {
            wb.set_properties(
                &rust_xlsxwriter::DocProperties::new().set_creation_datetime(&created),
            );
        }
    }
    let mut fmts = Formats::new();
    fmts.marking = crate::report_export::internal_incomplete_marking(report, opts);
    let model_stages = crate::report_export::model_stages(report);

    sheets::write_start_here(
        &mut wb,
        &fmts,
        &sheets::StartFacts {
            report,
            opts,
            scorecard: scorecard::scorecard_rows(reviewed, &rows, &dep_rows, corpus),
            advisories: scorecard::advisory_counts(&dep_rows),
            counts,
            totals: report_counts,
            work_lines: subgroups::work_estimate(lay.plan.iter().copied()).lines(),
            package_made_on: opts.package_made_on(),
            coverage_summary: coverage_summary_line(
                reviewed.rule_outcomes().tally().unwrap_or_else(|| {
                    crate::report_export::rule_results::ResultTally::of(
                        coverage_rows
                            .iter()
                            .map(|r| (r.result, r.not_fully_checked)),
                    )
                }),
                multi_repo,
            ),
            model_stages: &model_stages,
            possible_false_positives: opts.internal.then(|| possible_false_positive_counts(&rows)),
            possible_duplicates: opts.internal.then(|| possible_duplicate_counts(&rows)),
        },
    )
    .context("writing the Start here sheet")?;
    for table in &tables {
        tables::write_table(&mut wb, &fmts, table)
            .with_context(|| format!("writing the {} sheet", table.name))?;
    }

    // Confidentiality (2026-10-24 decision): every sheet's footer prints the SAME line as
    // every PDF page footer (one producer, `report_export::confidentiality_marking`), left,
    // with the page number right. Applied after every sheet exists, so a sheet added later
    // cannot be missed. The release gate reads the footers back and checks them.
    let marking = crate::report_export::confidentiality_marking(&report.provenance, opts);
    let footer = sheet_footer(&marking.line);
    for ws in wb.worksheets_mut() {
        ws.set_footer(&footer);
    }

    wb.save_to_buffer()
        .context("serializing the xlsx workbook to bytes")
}

/// The sheet footer for a confidentiality line: the line on the left (`&L`), "Page N of M" on
/// the right. `&` is Excel's footer control character, so a literal one in the line (a client
/// called "Smith & Jones") is doubled.
pub(crate) fn sheet_footer(line: &str) -> String {
    format!("&L{}&RPage &P of &N", line.replace('&', "&&"))
}

// ── `json/inspection.json` (product export, machine-readable sibling of the workbook) ────────

/// The `json/inspection.json` payload bundled into the product-export zip: the machine-readable
/// version of the Excel data. `findings` is the WHOLE non-FP (severity-desc-then-repo/path/
/// line-sorted) [`FindingRow`] set — the same `partition_rows` output the workbook is built
/// from, so the two can never disagree on a field value.
///
/// It is NOT the same set as the workbook's "All Findings" sheet, and this comment claimed it
/// was until 2026-10-12. Since the Pass-3 restructure the workbook PARTITIONS that set across
/// three destinations by [`FindingKind`] (see `kind_sheet`): "All Findings" takes only
/// Defect/Deviation/absent-kind rows, Conventions takes the informational ones, and Coverage's
/// "could not complete" section takes the not-assessed ones. `json/inspection.json` is deliberately
/// unpartitioned — a machine-readable export exists to be filtered by its consumer, and
/// dropping the informational rows from it would make the JSON a lossy subset of the workbook
/// it is supposed to be the complete sibling of.
///
/// That distinction is the whole point of writing it down: the code is right and the comment
/// was wrong, and someone trusting the comment would "restore parity" by DELETING rows from
/// the JSON. `req_pass3_every_exported_row_lands_on_exactly_one_sheet` pins the real
/// invariant — every row here lands on exactly one of the three sheets.
///
/// `provenance` and `summary` are reused VERBATIM from the already-built
/// [`crate::report_export::AuditReportJson`] (`cover` and `executive_summary` respectively)
/// rather than re-derived here — same discipline as the row data: one computation, three
/// consumers (PDF, xlsx, JSON).
#[derive(Serialize)]
pub struct FindingsExport {
    pub provenance: crate::report_export::CoverJson,
    pub summary: FindingsSummary,
    /// Every count of the package, the object `report_json` carries (worked out once).
    pub counts: crate::report_export::ReportCounts,
    /// #488: the framework references disclaimer of #487
    /// ([`camerata_rules::FRAMEWORK_REFERENCES_DISCLAIMER`]), present only when a finding carries
    /// a framework reference.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub framework_references_note: Option<String>,
    /// #490: one entry per framework item a problem of All problems relates to, the rows of the
    /// workbook's Framework items sheet. Absent (not empty) when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub framework_items: Option<Vec<crate::framework_items::FrameworkItem>>,
    pub findings: Vec<FindingRow>,
    /// H4: what the scan did not review (failed AI passes, files skipped for size or past the
    /// file cap), by path. Reused verbatim from `report_json.coverage_gaps`, like `provenance`.
    pub coverage: crate::report_export::CoverageGapsJson,
    /// The dependency files that were checked (repo, path, vendored or not), as the PDF and the
    /// workbook list them; absent when there were none. No row names a file without an advisory,
    /// and the release gate takes the names of the client's files from this document.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dependency_files_checked: Vec<crate::report_export::AuditedDependencyFileJson>,
    /// Every file that Semgrep did not read because it took too long; absent when there were none.
    /// The notes and the workbook name only the first of them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files_left_out_for_time: Vec<crate::scan_ledger::LeftOutFile>,
    /// Where the services of a multi-repo project differ on a rule, reused verbatim from
    /// `report_json.patterns_across_services`. An observation: it is never inside `findings`,
    /// carries no severity and is in no count. The key is absent for a one-repo project.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patterns_across_services: Option<crate::report_export::PatternsAcrossServicesJson>,
    /// The review tree: category, rule and sub-group nodes with their label, cause, summary and
    /// counts from the rows (design 3B). A client package carries only what the client reads; an
    /// internal one adds the architect's triage of each node.
    pub tree: TreeJson,
    /// The places of other rules that a ruled-out row still carries: a ruling on a row clears its
    /// own rule, not another rule's site a merge put on it. The overlay unfolds each such place
    /// into a row of its own, so this is empty (and absent) in a normal export; it is a backstop,
    /// and the release gate refuses a package that lists anything here.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub open_beside_ruled_out: Vec<OpenSiteJson>,
    /// The Fixes: the rule groups whose places are one change, with every place and rule of each
    /// (item #1). Every row's `fix_id` names one of these.
    pub fixes: Vec<FixJson>,
    /// The Tasks (#690): one thing a developer needs to do, covering one or more Fixes, and one
    /// ticket of `csv/tickets.csv`. Every Fix to do is in exactly one, named by its id in `fix_ids`.
    pub tasks: Vec<tasks::TaskJson>,
    /// The delivered inspection this one continues from (#418), set by the package assembly.
    /// Absent for a first inspection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earlier_inspection: Option<crate::reinspection::earlier::naming::EarlierNamed>,
}

/// The Row ids of the rows shown as major problems (at critical or high severity, #1133) once the
/// rule corpus's own bounds are applied to each row (`corpus`; none loaded applies the bounds that
/// need no rule), each with its tier. The release gate holds each of these to a decision
/// ([`crate::release_gate::needs_decision`]); a review screen lists them too. The same bound
/// function the exporters partition with ([`crate::severity_bounds::bounded_severity`]), applied
/// row by row, so the screen does not build the whole findings export.
pub(crate) fn shown_major_site_ids_of(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
) -> ShownMajor {
    let mut shown = ShownMajor::default();
    for f in &reviewed.report().findings {
        let severity = crate::severity_bounds::bounded_severity(f, corpus);
        if let Some(why) = crate::release_gate::needs_decision::Why::of_severity(&severity) {
            shown
                .ids
                .insert(crate::report_export::site_id(&f.site_key), why);
            shown.keys.insert(f.site_key.clone());
        }
    }
    shown
}

/// The rows shown as major problems, by Row id with their tier (what the gate reads) and by site
/// key (what a review screen reads).
#[derive(Debug, Default)]
pub(crate) struct ShownMajor {
    pub ids: std::collections::HashMap<String, crate::release_gate::needs_decision::Why>,
    pub keys: std::collections::HashSet<String>,
}

impl FindingsExport {
    /// The Row ids ([`crate::report_export::RowFacts::site_id`]) of the rows shown as major
    /// problems (at critical or high severity), each with its tier: the severity the PDF and the
    /// workbook print, with every bound applied. The release gate holds each of these to a
    /// reviewer's decision ([`crate::release_gate::needs_decision`]).
    pub(crate) fn shown_major_site_ids(
        &self,
    ) -> std::collections::HashMap<&str, crate::release_gate::needs_decision::Why> {
        self.findings
            .iter()
            .filter_map(|r| {
                crate::release_gate::needs_decision::Why::of_severity(&r.severity)
                    .map(|why| (r.facts.site_id.as_str(), why))
            })
            .collect()
    }
}

/// The `summary` of json/inspection.json: the executive summary's sentence and its tallies, every tally
/// read from the counts object so no field contradicts `counts`. The old row tallies
/// `curated_total` and `open` are retired words and are not in the file.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct FindingsSummary {
    pub narrative: String,
    pub is_override: bool,
    pub candidates_reviewed: usize,
    pub excluded_false_positive: usize,
    /// Problems that need a reviewer's decision (`counts.problems.needs_decision`).
    pub held_for_review: usize,
    pub dependency_advisories: usize,
    /// Problems for action by fix order (`counts.problems.first`, `next` and `later`).
    pub do_now: usize,
    pub do_next: usize,
    pub plan: usize,
    /// Problems every row of which is accepted (`counts.problems.accepted`).
    pub accepted: usize,
    /// The hours of all critical work and of everything marked First, with the Fixes that have no
    /// estimate named beside them.
    pub work_estimate: crate::report_export::estimate::WorkEstimate,
    pub failed_passes: Vec<String>,
    pub failed_passes_more_line: String,
}

impl FindingsSummary {
    fn of(
        s: &crate::report_export::ExecutiveSummaryJson,
        c: &crate::report_export::ReportCounts,
        work: &crate::report_export::estimate::WorkEstimate,
    ) -> Self {
        Self {
            work_estimate: work.clone(),
            narrative: s.narrative.clone(),
            is_override: s.is_override,
            candidates_reviewed: c.rows.total,
            excluded_false_positive: c.rows.ruled_out,
            held_for_review: c.problems.needs_decision,
            dependency_advisories: c.rows.dependency,
            do_now: c.problems.first,
            do_next: c.problems.next,
            plan: c.problems.later,
            accepted: c.problems.accepted,
            failed_passes: s.failed_passes.clone(),
            failed_passes_more_line: s.failed_passes_more_line.clone(),
        }
    }
}

/// One open place of a rule that a ruled-out row carries ([`FindingsExport::open_beside_ruled_out`]).
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct OpenSiteJson {
    pub repo: String,
    pub rule_id: String,
    pub path: String,
    pub line: usize,
    /// The package, when the place is an advisory's ([`crate::review_tree::place_subject`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub place_subject: String,
    /// The severity of the ruled-out row that carries the place (its host's), never lower: the
    /// counts file the place under it (fail closed).
    pub severity: String,
}

/// The places of other rules (or other services) that ruled-out rows still carry: every absorbed
/// site whose rule or service is not the row's own, and every rule the row also matches
/// ([`crate::onboard::patterns_matrix::is_other_rules_place`], the test the Patterns across
/// services cell uses). Collapsed sources (`flagged_by`) are the same site as the row and are
/// ruled with it.
///
/// A normal export lists nothing: the overlay unfolds every such place into a row of its own and
/// removes it from the ruled-out row ([`crate::report_export::unfold`]). This stays as the
/// backstop for a reviewed report the overlay did not unfold, and the release gate refuses a
/// package whose key is not empty.
fn open_beside_ruled_out(reviewed: &ReviewedReport) -> Vec<OpenSiteJson> {
    use crate::onboard::patterns_matrix::is_other_rules_place;
    let dispositions = reviewed.dispositions();
    let mut out = Vec::new();
    for row in reviewed.report().findings.iter().filter(|f| {
        dispositions
            .get(&finding_key(f))
            .is_some_and(|d| d.state == "FalsePositive")
    }) {
        for site in &row.also_locations {
            if is_other_rules_place(row, &site.repo, &site.rule_id) {
                out.push(OpenSiteJson {
                    repo: site.repo.clone(),
                    rule_id: site.rule_id.clone(),
                    path: site.path.clone(),
                    line: site.line,
                    place_subject: String::new(),
                    severity: row.severity.clone(),
                });
            }
        }
        for rule in &row.also_matches {
            if is_other_rules_place(row, &row.repo, rule) {
                out.push(OpenSiteJson {
                    repo: row.repo.clone(),
                    rule_id: rule.clone(),
                    path: row.path.clone(),
                    line: row.line,
                    place_subject: crate::review_tree::place_subject_of(
                        if row.rule_id == *rule { rule } else { "" },
                        row.line,
                        &row.snippet,
                    )
                    .to_string(),
                    severity: row.severity.clone(),
                });
            }
        }
    }
    out
}

/// One Fix in `json/inspection.json`: its rule groups, places and rules and, for a dependency
/// upgrade, the versions it moves (#1609).
#[derive(Serialize)]
pub struct FixJson {
    #[serde(flatten)]
    pub node: crate::review_tree::FixNode,
    /// `None` (and none of its keys written) for a Fix that is no dependency upgrade.
    #[serde(flatten)]
    pub upgrade: Option<crate::dep_upgrade_groups::UpgradeJson>,
}

/// The Fix itself is what every reader of the list wants, so it is read straight through.
impl std::ops::Deref for FixJson {
    type Target = crate::review_tree::FixNode;

    fn deref(&self) -> &Self::Target {
        &self.node
    }
}

/// The tree in `json/inspection.json`.
#[derive(Serialize)]
pub struct TreeJson {
    pub nodes: Vec<crate::report_export::tree_view::TreeNodeView>,
}

/// Build the `json/inspection.json` payload — the JSON sibling of [`build_workbook`]. Takes the
/// already-built `report_json` (the SAME [`crate::report_export::AuditReportJson`] the PDF
/// was compiled from and the caller also passes to `build_workbook`'s call site) so
/// `provenance`/`summary` are reused, never recomputed a second time from `report` directly.
/// `pub` (not `pub(crate)`): needed both by `lib.rs`'s product-export route and by the
/// integration test `tests/generate_sample_report.rs`, which links `camerata-server` as an
/// external crate.
/// #490: the package's framework items, from All problems' own places in its own order: the
/// one list the workbook's Framework items sheet, `json/inspection.json` and the PDF print.
pub fn framework_items(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    chosen_options: &HashMap<String, String>,
    internal: bool,
) -> Vec<crate::framework_items::FrameworkItem> {
    // No rule of the snapshot maps to anything: there is no item, so nothing is built.
    if corpus.is_none_or(|c| c.iter().all(|rule| rule.frameworks.is_empty())) {
        return Vec::new();
    }
    #[cfg(test)]
    framework_item_builds::count();
    let (rows, dep_rows) = partition_rows_for(reviewed, corpus, chosen_options, internal);
    let plan_rows = subgroups::in_plan_order(subgroups::fix_facts(
        reviewed, &rows, &dep_rows, corpus, false,
    ));
    let sorted_deps = sheets::sorted_deps(&dep_rows);
    let multi_repo = reviewed.report().repos.len() > 1;
    let lay = sheets::Layout::new(&rows, &plan_rows, &sorted_deps, internal, multi_repo);
    framework_items_sheet::items_of_layout(&lay)
}

/// How many times [`framework_items`] built its rows, plan and layout on this thread.
#[cfg(test)]
pub(crate) mod framework_item_builds {
    thread_local!(static BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

    pub(super) fn count() {
        add(1);
    }

    pub(crate) fn add(builds: usize) {
        BUILDS.with(|b| b.set(b.get() + builds));
    }

    pub(crate) fn taken() -> usize {
        BUILDS.with(|b| b.replace(0))
    }
}

pub fn build_findings_export(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    report_json: &crate::report_export::AuditReportJson,
    chosen_options: &HashMap<String, String>,
) -> FindingsExport {
    let (rows, dep_rows) =
        partition_rows_for(reviewed, corpus, chosen_options, report_json.internal);
    let open_beside_ruled_out = open_beside_ruled_out(reviewed);
    let tasks = {
        let plan = subgroups::plan_facts(reviewed, &rows, &dep_rows, corpus);
        let plan: Vec<&subgroups::FixFacts> = plan.iter().collect();
        tasks::tasks_json(&plan, &tasks::tasks_of(&plan))
    };
    // The versions of each upgrade, from the one place the workbook and the PDF read them (#1609).
    // An upgrade whose every advisory is carried or waived is still a Fix of the file.
    let mut upgrades: HashMap<String, crate::dep_upgrade_groups::UpgradeJson> =
        subgroups::fix_facts(reviewed, &rows, &dep_rows, corpus, true)
            .into_iter()
            .filter_map(|g| g.upgrade.map(|u| (g.id, u.json())))
            .collect();
    // Built once for the export, by `build_report_json`.
    let framework_items =
        Some(report_json.framework_item_list.clone()).filter(|items| !items.is_empty());
    let findings: Vec<FindingRow> = rows.into_iter().filter(|r| !r.is_fp).collect();
    let framework_references_note =
        shows_framework_references(&findings.iter().collect::<Vec<_>>())
            .then(|| camerata_rules::FRAMEWORK_REFERENCES_DISCLAIMER.to_string());
    FindingsExport {
        earlier_inspection: None,
        framework_references_note,
        framework_items,
        tasks,
        open_beside_ruled_out,
        provenance: report_json.cover.clone(),
        summary: FindingsSummary::of(
            &report_json.executive_summary,
            &report_json.counts,
            &report_json.three_things.work,
        ),
        counts: report_json.counts.clone(),
        findings,
        coverage: report_json.coverage_gaps.clone(),
        dependency_files_checked: report_json.dependency_snapshot.audited_files.clone(),
        files_left_out_for_time: reviewed.report().ledger.left_out_for_time().to_vec(),
        patterns_across_services: report_json.patterns_across_services.clone(),
        tree: TreeJson {
            nodes: crate::report_export::tree_view::tree_view(reviewed, report_json.internal),
        },
        fixes: {
            let report = reviewed.report();
            let mut fixes =
                crate::review_tree::FixIndex::new(report.tree.as_ref(), &report.findings)
                    .fixes()
                    .to_vec();
            // The places are the client's own paths, so they pass the same sanitising as the rows.
            // The site keys of a split Fix are the reviewer's own handles, not a client's data.
            for fx in fixes.iter_mut() {
                fx.site_keys.clear();
            }
            for place in fixes.iter_mut().flat_map(|f| f.places.iter_mut()) {
                place.path = crate::report_export::strip_zero_width(&place.path).into_owned();
            }
            fixes
                .into_iter()
                .map(|node| FixJson {
                    upgrade: upgrades.remove(&node.id),
                    node,
                })
                .collect()
        },
    }
}

/// Build the per-dataset JSON exports that ride in the product ZIP under `json/`. Each file is
/// a second SERIALIZER over the SAME typed row structs the xlsx sheets are built from (the exact
/// `partition_rows` + `build_*` outputs [`build_workbook`] uses, called here identically), never
/// an independent walk of the scan - so `json/`, the xlsx, and `json/inspection.json` can never
/// disagree. Returns `(archive_path, pretty-JSON bytes)` pairs.
///
/// The eight machine-readable datasets every product package ships: defined once, in
/// `package_paths`, and read from here by the exports and the release gate.
pub use camerata_api_types::package_paths::DATASETS;

/// `json/all-findings.json` is the flat sibling of `json/inspection.json`'s `findings` array (the whole
/// non-FP set); the other files are the partitioned sheet tables, each its own one-table file.
pub fn build_json_exports(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    opts: &ReportOptions,
) -> anyhow::Result<Vec<(String, Vec<u8>)>> {
    let report = reviewed.report();
    let (rows, dep_rows) =
        partition_rows_for(reviewed, corpus, &opts.chosen_options, opts.internal);
    let live_rows: Vec<&FindingRow> = rows.iter().filter(|r| !r.is_fp).collect();
    let fp_rows: Vec<&FindingRow> = rows.iter().filter(|r| r.is_fp).collect();
    let findings_rows: Vec<&FindingRow> = live_rows
        .iter()
        .copied()
        .filter(|r| kind_sheet(r) == KindSheet::Findings)
        .collect();
    let convention_sheet_rows: Vec<&FindingRow> = live_rows
        .iter()
        .copied()
        .filter(|r| kind_sheet(r) == KindSheet::Conventions)
        .collect();
    let coverage_kind_rows: Vec<&FindingRow> = live_rows
        .iter()
        .copied()
        .filter(|r| kind_sheet(r) == KindSheet::Coverage)
        .collect();

    let deviation_groups = build_deviation_groups(&findings_rows, Some(report), corpus);
    let convention_rows = build_convention_rows(&convention_sheet_rows, corpus);
    let not_assessed_rows = build_not_assessed_rows(&coverage_kind_rows, corpus);
    let coverage_rows = build_coverage_rows(reviewed, &rows, corpus);
    let rules_applied_rows = build_rules_applied_rows(report, corpus);

    // One (path, bytes) per table; pretty-printed for a diffable, human-skimmable file.
    Ok(vec![
        (
            ALL_FINDINGS_JSON.to_string(),
            serde_json::to_vec_pretty(&live_rows)?,
        ),
        (
            json_path(DS_DEVIATIONS),
            serde_json::to_vec_pretty(&deviation_groups)?,
        ),
        (
            json_path(DS_CONVENTIONS),
            serde_json::to_vec_pretty(&convention_rows)?,
        ),
        (
            json_path(DS_NOT_ASSESSED),
            serde_json::to_vec_pretty(&not_assessed_rows)?,
        ),
        (
            json_path(DS_DEPENDENCIES),
            serde_json::to_vec_pretty(&dep_rows)?,
        ),
        (
            json_path(DS_FALSE_POSITIVES),
            serde_json::to_vec_pretty(&fp_rows)?,
        ),
        (
            json_path(DS_COVERAGE),
            serde_json::to_vec_pretty(&coverage_rows)?,
        ),
        (
            json_path(DS_RULES_APPLIED),
            serde_json::to_vec_pretty(&rules_applied_rows)?,
        ),
    ])
}

/// Convert a JSON array-of-objects (one row per object) into RFC 4180 CSV bytes, via the `csv`
/// crate (never hand-rolled quoting). Header = the union of object keys in first-seen order, so
/// the column set is stable and complete even if a later row carries a key an earlier one
/// omitted. A scalar cell is written as its text; `null` as empty; a nested array/object (e.g.
/// a finding's flattened `kind` payload or its `also_locations`) as a COMPACT JSON string in the
/// one cell - CSV is flat, so a nested value is preserved losslessly as JSON rather than
/// dropped. Deriving CSV from the SAME JSON the `json/` files carry makes the two formats agree
/// by construction.
pub(crate) fn json_array_to_csv(
    dataset: &str,
    value: &serde_json::Value,
) -> anyhow::Result<Vec<u8>> {
    let rows = value.as_array().cloned().unwrap_or_default();

    // Header: union of keys, first-seen order.
    let mut headers: Vec<String> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for row in &rows {
        if let Some(obj) = row.as_object() {
            for k in obj.keys() {
                if seen.insert(k.clone()) {
                    headers.push(k.clone());
                }
            }
        }
    }
    // The dependencies dataset ends with its newest columns whatever order the rows wrote them
    // in: `status` and the decision are written only on a row that has one, so first-seen order
    // would otherwise put `status` after them when the first row is active and a later one is
    // carried from the baseline. Every other column keeps its first-seen position.
    if dataset == DS_DEPENDENCIES {
        let mut tail: Vec<String> = [
            "scope",
            "severity_adjustments",
            "disposition_kind",
            "disposition_label",
        ]
        .into_iter()
        .filter(|key| headers.iter().any(|h| h == key))
        .map(str::to_string)
        .collect();
        headers.retain(|h| !tail.contains(h));
        headers.append(&mut tail);
    }

    let mut wtr = csv::WriterBuilder::new().from_writer(Vec::new());
    wtr.write_record(&headers)?;
    for row in &rows {
        let obj = row.as_object();
        let record: Vec<String> = headers
            .iter()
            .map(|key| match obj.and_then(|o| o.get(key)) {
                None | Some(serde_json::Value::Null) => String::new(),
                Some(serde_json::Value::String(s)) => s.clone(),
                Some(serde_json::Value::Bool(b)) => b.to_string(),
                Some(serde_json::Value::Number(n)) => n.to_string(),
                // #488: a finding's framework references are their labels, joined.
                Some(other) if key == crate::framework_refs::FIELD => {
                    crate::framework_refs::csv_cell(other)
                        .unwrap_or_else(|| serde_json::to_string(other).unwrap_or_default())
                }
                // Flat format: a nested value is kept losslessly as compact JSON in its cell.
                Some(other) => serde_json::to_string(other).unwrap_or_default(),
            })
            .collect();
        wtr.write_record(crate::csv_cell::safe_record(&record))?;
    }
    Ok(wtr.into_inner()?)
}

/// Build the per-dataset CSV exports that ride in the product ZIP under `csv/` - the plain-table
/// sibling of [`build_json_exports`]. Each CSV is derived from the EXACT JSON that file's `json/`
/// sibling carries (via [`json_array_to_csv`]), so `csv/`, `json/`, the xlsx, and `json/inspection.json`
/// all trace to the one `partition_rows` pass and cannot disagree. Returns `(csv/<name>.csv,
/// bytes)` pairs mirroring the eight JSON tables.
pub fn build_csv_exports(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    opts: &ReportOptions,
) -> anyhow::Result<Vec<(String, Vec<u8>)>> {
    csv_exports_of(
        &build_json_exports(reviewed, corpus, opts)?,
        reviewed,
        corpus,
        opts,
    )
}

/// [`build_csv_exports`] of the `json` tables that are already built.
fn csv_exports_of(
    json: &[(String, Vec<u8>)],
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    opts: &ReportOptions,
) -> anyhow::Result<Vec<(String, Vec<u8>)>> {
    // WO9b: one ticket per sub-group, for a client's Jira, Linear or GitHub Issues importer.
    type File = (String, Vec<u8>);
    let mut files: Vec<Work<'_, anyhow::Result<File>>> = vec![Box::new(|| {
        let tickets = tickets::tickets_csv(reviewed, corpus, &opts.chosen_options)?;
        Ok((tickets::TICKETS_CSV.to_string(), tickets))
    })];
    for (path, bytes) in json {
        files.push(Box::new(|| {
            // json/foo.json -> csv/foo.csv
            let name = path
                .strip_prefix(JSON_DIR)
                .and_then(|s| s.strip_suffix(".json"))
                .unwrap_or(path);
            let value: serde_json::Value = serde_json::from_slice(bytes)?;
            Ok((csv_path(name), json_array_to_csv(name, &value)?))
        }));
    }
    let mut csv: Vec<_> = side_by_side(files)
        .into_iter()
        .collect::<anyhow::Result<_>>()?;
    // The tickets are the last file of the folder.
    csv.rotate_left(1);
    Ok(csv)
}

/// Every table of the package: [`build_csv_exports`], then [`build_json_exports`], with the JSON
/// tables built once for both.
pub(crate) fn build_table_exports(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    opts: &ReportOptions,
) -> anyhow::Result<Vec<(String, Vec<u8>)>> {
    let json = build_json_exports(reviewed, corpus, opts)?;
    let mut tables = csv_exports_of(&json, reviewed, corpus, opts)?;
    tables.extend(json);
    Ok(tables)
}

pub(crate) mod fix_lead;
mod framework_items_sheet;
pub mod review_sheets;
mod scorecard;
mod sheets;
mod subgroups;
mod tables;
pub mod vocabulary;
pub(crate) use subgroups::{
    effort_majority, no_tree_note, own_name as rule_own_name, pdf_sections, PdfSections,
};
pub mod tasks;
pub mod tickets;
pub mod triage_log;
mod what_to_do;

#[cfg(test)]
mod triage_log_tests;

/// #855: the Not checked sheet carries smart contract code, each type not recognized, the rule
/// groups applied and the stacks read under the general rules only.
#[cfg(test)]
mod coverage_not_read_tests;

#[cfg(test)]
mod listed_cell_tests;

/// Columns without a value are left out, and the places of one review level are one number.
#[cfg(test)]
mod empty_columns_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::onboard::{AuditedRef, Finding, ScanProvenance};
    use crate::report_export::DispositionWire;
    use std::io::Read;

    mod compared_with;
    mod dependency_columns;
    mod dependency_override_fix;
    mod dependency_place;
    mod dependency_versions;
    mod dependency_via_fix;
    mod export_scale;
    mod fix_fold_scale;
    mod fix_names;
    mod fix_rule_places;
    mod places_departing;
    mod related_citation;
    mod said_in_full;

    fn finding(rule_id: &str, path: &str, line: usize, severity: &str) -> Finding {
        Finding {
            repo: "owner/repo".to_string(),
            path: path.to_string(),
            line,
            rule_id: rule_id.to_string(),
            severity: severity.to_string(),
            snippet: format!("snippet-{line}"),
            detail: format!("detail for {rule_id}"),
            ..Finding::default()
        }
    }

    pub(super) fn report_with(findings: Vec<Finding>, audited_rule_ids: Vec<&str>) -> ScanReport {
        ScanReport {
            run_id: None,
            tree: None,
            discarded: Vec::new(),
            repos_not_inspected: Vec::new(),
            recommendations_by_repo: Vec::new(),
            conventions: Vec::new(),
            patterns_across_services: Default::default(),
            system_map: None,
            architecture_review: None,
            app_server: None,
            app_database: None,
            volume_by_repo: Default::default(),
            repos: vec!["owner/repo".to_string()],
            stacks: Vec::new(),
            files_scanned: 10,
            test_file_count: 0,
            files_excluded: 2,
            excluded_noise_lines: None,
            code_chars: 5000,
            code_lines: 400,
            code_lines_by_language: Vec::new(),
            excluded_mechanical_rules: Vec::new(),
            findings,
            proposed_rules: Vec::new(),
            gated: false,
            blocked: false,
            ai_blocked_reason: None,
            ai_error: None,
            message: None,
            actual_usage: None,
            deep: None,
            coverage_notes: Vec::new(),
            provenance: ScanProvenance {
                group_review_model: None,
                audited_refs: vec![AuditedRef {
                    repo: "owner/repo".to_string(),
                    sha: Some("abcdef1234567890".to_string()),
                    branch: Some("main".to_string()),
                    dirty: false,
                    ..AuditedRef::default()
                }],
                audit_model: Some("test-model".to_string()),
                calibration_model: Some("test-cal-model".to_string()),
                clone_judge_model: None,
                mode: "parallel".to_string(),
                thorough: false,
                deep: false,
                rules_fingerprint: "fp".to_string(),
                audited_rule_ids: audited_rule_ids.into_iter().map(String::from).collect(),
                camerata_version: "0.0.0-test".to_string(),
                osv_scanner_version: Some("1.9.0".to_string()),
                vulnerability_data: None,
                started_at: "2026-07-23T00:00:00Z".to_string(),
                finished_at: "2026-07-23T00:05:00Z".to_string(),
                model_sessions: Vec::new(),
                scanned_with: None,
                inspection_started_at: None,
                batch_highlight_budget_seconds: None,
            },
            recommendations: std::collections::HashMap::new(),
            failed_passes: Vec::new(),
            ledger: crate::scan_ledger::ScanLedger::new(),
            ai_call_map: Default::default(),
        }
    }

    fn wire(state: &str, reason: &str) -> DispositionWire {
        DispositionWire {
            state: state.to_string(),
            reason: reason.to_string(),
            bucket: String::new(),
            confirmed_by_client: false,
        }
    }

    fn empty_opts() -> ReportOptions {
        ReportOptions::default()
    }

    fn read_zip_entry(bytes: &[u8], name: &str) -> String {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .expect("workbook must be a valid zip");
        let mut file = archive
            .by_name(name)
            .unwrap_or_else(|_| panic!("missing zip entry {name}"));
        let mut s = String::new();
        file.read_to_string(&mut s)
            .expect("entry must be UTF-8 text");
        s
    }

    fn any_worksheet_xml_containing(bytes: &[u8], needle: &str) -> bool {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .expect("workbook must be a valid zip");
        for i in 0..archive.len() {
            let mut file = archive.by_index(i).expect("zip entry");
            let name = file.name().unwrap().to_string();
            if !name.starts_with("xl/worksheets/") {
                continue;
            }
            let mut s = String::new();
            if file.read_to_string(&mut s).is_ok() && s.contains(needle) {
                return true;
            }
        }
        false
    }

    /// The `xl/worksheets/sheetN.xml` entry backing a worksheet NAME. `rust_xlsxwriter`
    /// writes sheets in add order and `xl/workbook.xml` declares them in that same order, so
    /// the Nth declared name is `sheetN.xml`. Resolving by NAME rather than hard-coding an
    /// index means a sheet inserted ahead of the one under test cannot silently repoint an
    /// assertion at the wrong sheet — which is precisely the failure mode a multi-sheet
    /// restructure introduces.
    fn sheet_entry_for(bytes: &[u8], sheet_name: &str) -> String {
        let wb = read_zip_entry(bytes, "xl/workbook.xml");
        let names: Vec<String> = wb
            .split("<sheet name=\"")
            .skip(1)
            .map(|c| c[..c.find('"').expect("a declared sheet name is quoted")].to_string())
            .collect();
        let idx = names
            .iter()
            .position(|n| n == sheet_name)
            .unwrap_or_else(|| panic!("no worksheet named {sheet_name:?}; have {names:?}"));
        format!("xl/worksheets/sheet{}.xml", idx + 1)
    }

    /// Every shared-string VALUE actually referenced by cells on ONE worksheet.
    ///
    /// The shared-strings pool is workbook-wide, so a pool-level `contains` cannot tell which
    /// SHEET a string landed on. "This row must be on Conventions and NOT among the findings"
    /// and "no internal vocabulary may reach a client-facing cell on this sheet" are both
    /// per-sheet claims, and a pool-level check would pass vacuously on either.
    fn sheet_cell_strings(bytes: &[u8], sheet_name: &str) -> Vec<String> {
        let sheet_xml = read_zip_entry(bytes, &sheet_entry_for(bytes, sheet_name));
        let shared_xml = read_zip_entry(bytes, "xl/sharedStrings.xml");
        let unescape = |s: &str| {
            s.replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&#39;", "'")
                .replace("&amp;", "&")
        };
        let pool: Vec<String> = shared_xml
            .split("<si>")
            .skip(1)
            .filter_map(|si| {
                // Mirrors `cell_text`: within an `<si>` chunk the first `>` closes the
                // `<t ...>` open tag (which may carry `xml:space="preserve"`).
                let start = si.find('>')? + 1;
                let end = si[start..].find("</t>")? + start;
                Some(unescape(&si[start..end]))
            })
            .collect();
        let mut out = Vec::new();
        for chunk in sheet_xml.split("t=\"s\"").skip(1) {
            let Some(v_at) = chunk.find("<v>") else {
                continue;
            };
            let v_start = v_at + 3;
            let Some(v_len) = chunk[v_start..].find("</v>") else {
                continue;
            };
            if let Ok(i) = chunk[v_start..v_start + v_len].parse::<usize>() {
                if let Some(s) = pool.get(i) {
                    out.push(s.clone());
                }
            }
        }
        out
    }

    /// The number of DATA rows on a named worksheet (every `<row ` minus its header row).
    fn sheet_data_row_count(bytes: &[u8], sheet_name: &str) -> usize {
        let sheet_xml = read_zip_entry(bytes, &sheet_entry_for(bytes, sheet_name));
        sheet_xml.matches("<row ").count().saturating_sub(1)
    }

    /// A table sheet as a dense grid with its header row first (the lines above the header of
    /// All source rows are removed).
    fn table_grid(bytes: &[u8], sheet: &str) -> Vec<Vec<String>> {
        let grid = crate::release_gate::xlsx_sheet_grid(bytes, sheet).expect("the sheet exists");
        let above = if sheet == vocabulary::ALL_SOURCE_ROWS {
            2
        } else {
            0
        };
        grid.into_iter().skip(above).collect()
    }

    /// The text of the cell under `header` in data row `row` (1 is the first row under the
    /// header), found by the header's name so a column moving cannot repoint a test.
    fn cell_by_header(bytes: &[u8], sheet: &str, header: &str, row: usize) -> String {
        let grid = table_grid(bytes, sheet);
        let col = grid[0]
            .iter()
            .position(|h| h == header)
            .unwrap_or_else(|| panic!("no {header:?} column on {sheet:?}: {:?}", grid[0]));
        grid.get(row)
            .and_then(|r| r.get(col))
            .cloned()
            .unwrap_or_default()
    }

    /// [`cell_by_header`] of a numeric cell.
    fn number_by_header(bytes: &[u8], sheet: &str, header: &str, row: usize) -> f64 {
        let text = cell_by_header(bytes, sheet, header, row);
        text.parse().unwrap_or_else(|e| {
            panic!("{sheet:?} / {header:?} row {row} is not a number ({e}): {text:?}")
        })
    }

    /// Every cell of the column under `header`, data rows only.
    fn column_by_header(bytes: &[u8], sheet: &str, header: &str) -> Vec<String> {
        let grid = table_grid(bytes, sheet);
        let col = grid[0]
            .iter()
            .position(|h| h == header)
            .unwrap_or_else(|| panic!("no {header:?} column on {sheet:?}: {:?}", grid[0]));
        grid.iter()
            .skip(1)
            .map(|r| r.get(col).cloned().unwrap_or_default())
            .collect()
    }

    // ── Header schema is stable and in order ───────────────────────────────────

    /// All problems prints the proposal's plain columns in order, then the technical band with
    /// the ids; every header is one the vocabulary names.
    #[test]
    fn all_problems_headers_are_the_vocabularys_in_the_proposed_order() {
        let report = report_with(vec![finding("SEC-1", "a.rs", 1, "critical")], vec!["SEC-1"]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        let grid = table_grid(&bytes, vocabulary::ALL_PROBLEMS);
        let headers = &grid[0];
        let at = |h: &str| {
            headers
                .iter()
                .position(|x| x == h)
                .unwrap_or_else(|| panic!("no {h:?} in {headers:?}"))
        };
        use vocabulary as v;
        let plain_in_order = [
            v::H_FIX_ORDER,
            v::H_SEVERITY,
            v::H_PROBLEM,
            v::H_FILE,
            v::H_LINE,
            v::H_REPO,
            v::H_RULES,
            v::H_AREA,
            v::H_WHAT_TO_DO_HERE,
        ];
        for pair in plain_in_order.windows(2) {
            assert!(
                at(pair[0]) < at(pair[1]),
                "{:?} must precede {:?}",
                pair[0],
                pair[1]
            );
        }
        // The way back sits between the plain columns and the technical band.
        let back = at(v::H_BACK_TO_START);
        assert!(at(v::H_SEVERITY_NOTE) < back);
        for h in [
            v::H_ROW_ID,
            v::H_FIX_ID,
            v::H_RULE_IDS,
            v::H_KIND,
            v::H_STATUS,
        ] {
            assert!(back < at(h), "{h:?} belongs in the technical band");
        }
    }

    // ── Workbook magic + basic shape ────────────────────────────────────────────

    #[test]
    fn build_workbook_returns_a_valid_xlsx_with_pk_magic() {
        let f = finding("SEC-1", "a.rs", 1, "critical");
        let report = report_with(vec![f], vec!["SEC-1"]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .expect("build_workbook must succeed");
        assert!(!bytes.is_empty());
        assert_eq!(
            &bytes[0..2],
            b"PK",
            "xlsx must start with the zip magic bytes"
        );
    }

    #[test]
    fn json_exports_cover_every_table_and_parse() {
        let critical = finding("SUPABASE-RLS-ENABLED-1", "a.sql", 1, "critical");
        let mut dep = finding(DEP_AUDIT_RULE_ID, "Cargo.lock", 0, "high");
        dep.snippet = "foo@1.0.0".to_string();
        let report = report_with(vec![critical, dep], vec!["SUPABASE-RLS-ENABLED-1"]);
        let sealed = report.clone().seal();

        let exports = build_json_exports(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            None,
            &empty_opts(),
        )
        .unwrap();
        let names: Vec<&str> = exports.iter().map(|(n, _)| n.as_str()).collect();
        for expected in [
            "json/all-findings.json",
            "json/deviations.json",
            "json/conventions.json",
            "json/not-assessed.json",
            "json/dependencies.json",
            "json/false-positives.json",
            "json/coverage.json",
            "json/rules-applied.json",
        ] {
            assert!(names.contains(&expected), "missing {expected} in {names:?}");
        }
        assert_eq!(exports.len(), 8, "exactly the eight data tables");
        // Every file is valid, parseable JSON (an array).
        for (name, bytes) in &exports {
            let v: serde_json::Value = serde_json::from_slice(bytes)
                .unwrap_or_else(|e| panic!("{name} is not valid JSON: {e}"));
            assert!(v.is_array(), "{name} must be a JSON array of rows");
        }
    }

    #[test]
    fn csv_exports_cover_every_table_and_survive_nasty_cells() {
        // A detail with a comma, a double-quote and a newline - the exact RFC 4180 escaping
        // case a hand-rolled writer fails. It must round-trip as ONE cell, text intact.
        let mut f = finding("SEC-NO-RAW-SQL-CONCAT-1", "a.rs", 1, "high");
        f.detail = "line one, with a comma and a \"quote\"\nand a second line".to_string();
        let report = report_with(vec![f], vec!["SEC-NO-RAW-SQL-CONCAT-1"]);
        let sealed = report.clone().seal();

        let exports = build_csv_exports(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            None,
            &empty_opts(),
        )
        .unwrap();
        let names: Vec<&str> = exports.iter().map(|(n, _)| n.as_str()).collect();
        for expected in [
            "csv/all-findings.csv",
            "csv/deviations.csv",
            "csv/conventions.csv",
            "csv/not-assessed.csv",
            "csv/dependencies.csv",
            "csv/false-positives.csv",
            "csv/coverage.csv",
            "csv/rules-applied.csv",
            // WO9b: the ticket file rides with the eight datasets (it has no JSON sibling).
            "csv/tickets.csv",
        ] {
            assert!(names.contains(&expected), "missing {expected} in {names:?}");
        }
        assert_eq!(exports.len(), 9);

        // Parse all-findings.csv back and confirm the nasty detail survived as one field.
        let all = &exports
            .iter()
            .find(|(n, _)| n == "csv/all-findings.csv")
            .unwrap()
            .1;
        let mut rdr = csv::Reader::from_reader(all.as_slice());
        let headers = rdr.headers().unwrap().clone();
        let detail_col = headers
            .iter()
            .position(|h| h == "detail")
            .expect("detail column");
        let rec = rdr.records().next().expect("one data row").unwrap();
        assert_eq!(
            &rec[detail_col], "line one, with a comma and a \"quote\"\nand a second line",
            "the comma/quote/newline cell must round-trip intact"
        );
    }

    #[tokio::test]
    async fn json_all_findings_matches_findings_json_rows() {
        // The load-bearing parity gate: json/all-findings.json is byte-for-byte the same data
        // as json/inspection.json's `findings` array, because both serialize the SAME non-FP FindingRow
        // set from the SAME partition_rows pass. If they ever diverge, the artifacts disagree.
        let f = finding("SEC-NO-RAW-SQL-CONCAT-1", "a.rs", 1, "high");
        let report = report_with(vec![f], vec!["SEC-NO-RAW-SQL-CONCAT-1"]);
        let sealed = report.clone().seal();

        let report_json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            None,
            &empty_opts(),
        );
        let fe = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            None,
            &report_json,
            &HashMap::new(),
        );
        let expected = serde_json::to_value(&fe.findings).unwrap();

        let exports = build_json_exports(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            None,
            &empty_opts(),
        )
        .unwrap();
        let all_findings = &exports
            .iter()
            .find(|(n, _)| n == "json/all-findings.json")
            .expect("all-findings present")
            .1;
        let got: serde_json::Value = serde_json::from_slice(all_findings).unwrap();

        assert_eq!(
            got, expected,
            "json/all-findings.json must equal json/inspection.json's findings array"
        );
    }

    #[test]
    fn workbook_contains_the_expected_sheet_names_in_order() {
        let critical = finding("SUPABASE-RLS-ENABLED-1", "a.sql", 1, "critical");
        let mut dep = finding(DEP_AUDIT_RULE_ID, "Cargo.lock", 0, "high");
        dep.snippet = "foo@1.0.0".to_string();
        let report = report_with(vec![critical, dep], vec!["SUPABASE-RLS-ENABLED-1"]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        let workbook_xml = read_zip_entry(&bytes, "xl/workbook.xml");
        for expected in [
            "name=\"Start here\"",
            "name=\"All problems\"",
            "name=\"Dependencies\"",
            "name=\"Ruled out\"",
            "name=\"Rules checked\"",
        ] {
            assert!(
                workbook_xml.contains(expected),
                "workbook.xml missing {expected}: {workbook_xml}"
            );
        }
        // A9: the area is a column, not a tab. The rules on who may do what stand in one area.
        assert!(
            !workbook_xml.contains("name=\"Sign-in and permissions\""),
            "an area must not get a sheet of its own: {workbook_xml}"
        );
        assert!(column_by_header(&bytes, "All problems", "Area")
            .iter()
            .any(|a| a == "Sign-in and permissions"));
    }

    // ── C4-P4 residual defect 3: Index sheet "Audit" wording finishes the P6 rename ─────

    /// The Index sheet was left behind when the rest of the report moved from "Audit"/"audit"
    /// to the neutral "Codebase Inspection" product wording (P6, 2026-09-29) — its title row
    /// said "Camerata Audit", and its provenance rows said "Repos audited" / "Audit model"
    /// where the PDF cover/methodology already say "Repos inspected" / "Inspection model".
    /// Asserts the renamed strings are present and the word "audit" (any casing) never appears
    /// in the sheet's own label cells (column A) — "Camerata" itself contains no such
    /// substring, so this is a clean word-boundary check, not a scrub-then-check dance like the
    /// PDF template's equivalent test (which has to carve out internal field-accessor tokens).
    #[test]
    fn start_here_says_inspection_never_audit() {
        let f = finding("SEC-1", "a.rs", 1, "critical");
        let report = report_with(vec![f], vec!["SEC-1"]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        // Cell text in this workbook is stored by reference into the shared-strings table, not
        // inline in the worksheet XML (see `cell_text`'s own `t="s"` + `<v>index</v>` lookup) —
        // the Index sheet's actual label text lives in `xl/sharedStrings.xml`. That table is
        // workbook-wide (every sheet's strings share it), and a DIFFERENT, out-of-scope sheet
        // legitimately carries "auditor" (the False Positives sheet's "auditor-dispositioned"
        // reason text — about the human reviewer, not report branding) — so this checks the
        // three EXACT renamed/removed Index-sheet strings rather than a blanket "no audit
        // anywhere in the workbook" scan, which would false-positive on that unrelated string.
        let strings_xml = read_zip_entry(&bytes, "xl/sharedStrings.xml");

        assert!(
            strings_xml.contains("Codebase Inspection"),
            "Start here must use the 'Codebase Inspection' wording: {strings_xml}"
        );
        assert!(
            strings_xml.contains("Repos inspected"),
            "Start here must say 'Repos inspected', matching the PDF cover: {strings_xml}"
        );
        assert!(
            !strings_xml.contains("Camerata Audit "),
            "the old 'Camerata Audit' title wording must be gone: {strings_xml}"
        );
        assert!(
            !strings_xml.contains("Repos audited"),
            "the old 'Repos audited' wording must be gone: {strings_xml}"
        );
        assert!(
            !strings_xml.contains("Audit model"),
            "the old 'Audit model' wording must be gone: {strings_xml}"
        );
    }

    // ── P7: Coverage sheet's "Rules applied" appendix ────────────────────────────

    /// The Coverage sheet must carry a "Rules applied" appendix listing rule id, chosen
    /// alternative, evidence, and applicable yes/no for every recorded recommendation — so a
    /// wrong pick costs a glance at the workbook rather than surfacing as a false finding.
    #[test]
    fn coverage_sheet_lists_rules_applied_with_chosen_evidence_and_applicability() {
        let mut report = report_with(vec![], vec!["MULTI-RULE-1", "MULTI-RULE-2"]);
        report.recommendations.insert(
            "MULTI-RULE-1".to_string(),
            crate::ai_audit::RuleRecommendation {
                repo: String::new(),
                rule_id: "MULTI-RULE-1".to_string(),
                recommended_option_id: "opt-b".to_string(),
                recommendation_reasoning: "the repo already does it the B way".to_string(),
                hallucinated: false,
                operator_chosen: false,
                evidence: Some("src/api/list_users.rs:42 — cursor already threaded".to_string()),
                applicable: true,
                ..Default::default()
            },
        );
        report.recommendations.insert(
            "MULTI-RULE-2".to_string(),
            crate::ai_audit::RuleRecommendation {
                repo: String::new(),
                rule_id: "MULTI-RULE-2".to_string(),
                recommended_option_id: String::new(),
                recommendation_reasoning: "no evidence of this anywhere in the codebase"
                    .to_string(),
                hallucinated: false,
                operator_chosen: false,
                evidence: None,
                applicable: false,
                ..Default::default()
            },
        );
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();

        let shared_strings = read_zip_entry(&bytes, "xl/sharedStrings.xml");
        let contains = |needle: &str| {
            shared_strings.contains(needle) || any_worksheet_xml_containing(&bytes, needle)
        };

        assert!(
            contains("Alternative applied"),
            "the alternative-applied column on Rules checked"
        );
        assert!(contains("MULTI-RULE-1"), "applicable rule id");
        assert!(
            contains("src/api/list_users.rs:42"),
            "the evidence line must be recoverable from the workbook"
        );
        assert!(contains("MULTI-RULE-2"), "not-applicable rule id");
        assert!(
            contains("Not applicable"),
            "a not-applicable rule's chosen column must say so plainly"
        );
    }

    /// No recommendations recorded (a scan with no multi-option rules, or one predating P7) —
    /// the alternative columns of Rules checked are blank, never filled with a made-up pick.
    #[test]
    fn rules_checked_leaves_the_alternative_columns_blank_when_there_are_no_recommendations() {
        let report = report_with(vec![], vec!["SEC-1"]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        for header in ["Alternative applied", "Evidence for it"] {
            let cells = column_by_header(&bytes, "Rules checked", header);
            assert!(
                !cells.is_empty() && cells.iter().all(|c| c.is_empty()),
                "{header}: {cells:?}"
            );
        }
    }

    // ── The Area column matches `category_for` (the PDF's own scorecard grouping) ──

    #[test]
    fn the_area_column_matches_the_pdf_scorecard_areas() {
        let rls = finding("SUPABASE-RLS-ENABLED-1", "a.sql", 1, "critical");
        let arch = finding("ARCH-1", "b.rs", 2, "medium");
        let report = report_with(vec![rls, arch], vec![]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        // The areas are the ones of the one list. They are a column; no area has a sheet of its
        // own.
        let areas = column_by_header(&bytes, "All problems", "Area");
        let sign_in = camerata_api_types::areas::Area::SignIn.label();
        assert!(areas.iter().any(|a| a == sign_in), "{areas:?}");
        assert!(areas.iter().any(|a| a == "Architecture"), "{areas:?}");
        let workbook_xml = read_zip_entry(&bytes, "xl/workbook.xml");
        assert!(
            !workbook_xml.contains(&format!("name=\"{sign_in}\"")),
            "{workbook_xml}"
        );
    }

    // ── A9: a worksheet TAB NAME is never a slugified rule id ─────────────────

    /// req_a9: the per-area worksheets are named from the category, so a mangled category is
    /// not merely an ugly cell — it is the tab the client clicks on. This is the client-facing
    /// consequence the A9 scorecard fix exists to close, asserted at the surface a client
    /// actually sees.
    ///
    /// FAILS BEFORE THE CHANGE: `xl/workbook.xml` contained `name="Arch No"` and
    /// `name="Legacy Unmapped"` — the first two tokens of `ARCH-NO-CROSS-BOUNDARY-IMPORTS-1`
    /// and `LEGACY-UNMAPPED-1`, title-cased. Red output was
    /// `a worksheet tab is named "Arch No" — the rule id ARCH-NO-CROSS-BOUNDARY-IMPORTS-1
    /// slugified`.
    #[test]
    fn req_a9_no_worksheet_tab_is_named_after_a_slugified_rule_id() {
        let report = report_with(
            vec![
                finding("ARCH-NO-CROSS-BOUNDARY-IMPORTS-1", "src/a.rs", 1, "high"),
                finding("LEGACY-UNMAPPED-1", "src/b.rs", 2, "high"),
            ],
            vec![],
        );
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        let workbook_xml = read_zip_entry(&bytes, "xl/workbook.xml");
        for slug in ["Arch No", "Legacy Unmapped"] {
            assert!(
                !workbook_xml.contains(&format!("name=\"{slug}\"")),
                "a worksheet tab is named {slug:?} — a rule id slugified. A client opening the \
                 deliverable must never see internal vocabulary on a tab: {workbook_xml}"
            );
        }
        // Positive half: the real areas ARE on the Area column, so this is not green merely
        // because the problems vanished.
        let areas = column_by_header(&bytes, "All problems", "Area");
        assert!(areas.iter().any(|a| a == "API and server"), "{areas:?}");
        assert!(areas.iter().any(|a| a == "Other"), "{areas:?}");
    }

    // ── req_det: two workbook builds of ONE report are byte-identical ─────────

    /// req_det: building the SAME report twice, across a second boundary, must produce
    /// byte-identical workbooks.
    ///
    /// FAILS BEFORE THE CHANGE: `rust_xlsxwriter`'s `DocProperties` default stamps
    /// `ExcelDateTime::utc_now()` at second precision into `docProps/core.xml` as BOTH
    /// `dcterms:created` and `dcterms:modified`, and nothing pinned it. Red output was
    /// `two builds of ONE report must be byte-identical; … first difference at byte 1247`,
    /// the two windows reading `2026-10-12T14:02:58Z` and `2026-10-12T14:03:00Z`.
    ///
    /// The sleep is what makes this test honest — two builds in the same second passed under
    /// the OLD code, which is exactly why the export-equivalence test flaked about one run in
    /// four instead of failing outright.
    #[test]
    fn req_det_two_workbook_builds_of_one_report_are_byte_identical() {
        let report = report_with(
            vec![finding("SEC-NO-HARDCODED-SECRETS-1", "src/a.rs", 1, "high")],
            vec!["SEC-NO-HARDCODED-SECRETS-1"],
        );
        let sealed = report.clone().seal();
        let first = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            None,
            &empty_opts(),
        )
        .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1_100));
        let second = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            None,
            &empty_opts(),
        )
        .unwrap();

        let first_diff = first
            .iter()
            .zip(&second)
            .position(|(a, b)| a != b)
            .unwrap_or_else(|| first.len().min(second.len()));
        assert_eq!(
            first,
            second,
            "two builds of ONE report must be byte-identical; lengths {} vs {}, first \
             difference at byte {first_diff}",
            first.len(),
            second.len()
        );
    }

    /// req_det: the workbook's document properties state when the AUDIT ran, not when the
    /// bytes were written — the same correctness argument as the PDF's creation timestamp.
    /// `rust_xlsxwriter` writes `dcterms:created` and `dcterms:modified` from this one value,
    /// so both are checked.
    ///
    /// FAILS BEFORE THE CHANGE: both carried the wall clock at build time.
    #[test]
    fn req_det_workbook_doc_properties_carry_the_scan_time() {
        let report = report_with(
            vec![finding("SEC-NO-HARDCODED-SECRETS-1", "src/a.rs", 1, "high")],
            vec!["SEC-NO-HARDCODED-SECRETS-1"],
        );
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        let core = read_zip_entry(&bytes, "docProps/core.xml");
        // `report_with` stamps finished_at = 2026-07-23T00:05:00Z.
        assert!(
            core.contains("<dcterms:created xsi:type=\"dcterms:W3CDTF\">2026-07-23T00:05:00Z"),
            "dcterms:created must be the scan instant: {core}"
        );
        assert!(
            core.contains("<dcterms:modified xsi:type=\"dcterms:W3CDTF\">2026-07-23T00:05:00Z"),
            "dcterms:modified must be the scan instant too: {core}"
        );
    }

    /// req_det: the Index sheet's human-readable "Generated" row states the scan time, so the
    /// workbook a client reads agrees with the PDF cover rather than contradicting it.
    ///
    /// FAILS BEFORE THE CHANGE: that cell was `chrono::Utc::now()`, so a workbook re-exported
    /// months later claimed to have been generated months after the audit it describes — and
    /// it straddled a minute boundary under load, which is source 2 in
    /// `crates/cli/tests/inspect_export_equivalence.rs`'s normalization.
    #[test]
    fn req_det_index_generated_row_is_the_scan_time() {
        let report = report_with(
            vec![finding("SEC-NO-HARDCODED-SECRETS-1", "src/a.rs", 1, "high")],
            vec!["SEC-NO-HARDCODED-SECRETS-1"],
        );
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        let shared = read_zip_entry(&bytes, "xl/sharedStrings.xml");
        assert!(
            shared.contains("2026-07-23 00:05 UTC"),
            "the Index 'Generated' row must state the scan time: {shared}"
        );
    }

    #[test]
    fn categories_with_zero_findings_get_no_sheet() {
        // SUPABASE-RLS-ENABLED-1 is audited but never fires — it must show up in
        // Coverage/Index only, never as its own (empty, broken-looking) sheet.
        //
        // A9: the audited id is a real one now. The old fixture used `ZZZ-1` and asserted no
        // `name="Zzz"` tab; since `ZZZ-1` resolves to the generic "Other" bucket, that
        // assertion would have passed without the sheet-suppression logic doing anything —
        // a guard that cannot fail. The rule below has an area ("Sign-in and permissions") that
        // WOULD be a tab if the suppression broke.
        let report = report_with(vec![], vec!["SUPABASE-RLS-ENABLED-1"]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        let workbook_xml = read_zip_entry(&bytes, "xl/workbook.xml");
        assert!(
            !workbook_xml.contains("name=\"Sign-in and permissions\""),
            "an audited-but-empty category must not get its own sheet: {workbook_xml}"
        );
    }

    // ── False Positives sheet carries reasons ──────────────────────────────────

    #[test]
    fn false_positives_sheet_carries_the_auditor_reason() {
        let f = finding("SEC-1", "a.rs", 1, "high");
        let mut dispositions = HashMap::new();
        dispositions.insert(
            finding_key(&f),
            wire(
                "FalsePositive",
                "test fixture constant, not a live credential",
            ),
        );
        let report = report_with(vec![f], vec![]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        // `rust_xlsxwriter` pools repeated strings into `xl/sharedStrings.xml` rather than
        // inlining them per-cell, so the reason text is recoverable there (or, for a
        // constant-memory mode, inline in the sheet XML) — check both.
        let shared_strings = read_zip_entry(&bytes, "xl/sharedStrings.xml");
        assert!(
            shared_strings.contains("not a live credential")
                || any_worksheet_xml_containing(&bytes, "not a live credential"),
            "the FP reason must be recoverable from the workbook"
        );
    }

    // ── Recommended-Fix: binds to authored `remediation`, NEVER `directive` (Fix 1) ─────

    #[tokio::test]
    async fn recommended_fix_is_populated_from_authored_remediation() {
        let corpus_path = camerata_rules::corpus_path();
        let (corpus, errors) = camerata_rules::load_corpus_lenient(&corpus_path).await;
        assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");
        let mut f = finding(
            "SUPABASE-RLS-ENABLED-1",
            "supabase/migrations/1.sql",
            1,
            "critical",
        );
        f.captures
            .insert("table".to_string(), "profiles".to_string());
        let report = report_with(vec![f], vec![]);
        let (rows, _) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &HashMap::new(),
        );
        assert!(
            rows[0]
                .fix
                .as_deref()
                .is_some_and(|s| s.contains("profiles")),
            "the Recommended Fix column must be populated from authored remediation, got: {:?}",
            rows[0].fix
        );
    }

    // ── Provenance: a preview row never renders "Deterministic" (defect 3, 2026-10-07) ──

    /// A preview/external-tool row whose rule id resolves through the P3/commodity-taint
    /// grounding map to a GROUNDED corpus citation (the exact shape
    /// `report_export::taint_sqli_tool_rule_id_resolves_through_the_grounding_map` proves for
    /// `citation.kind`) must still show its OWN tool in the `provenance` column, never
    /// "Deterministic" — that word is reserved for a row Camerata's own floor actually
    /// produced. Provenance (who produced this row) and citation kind (whether a real
    /// external standard backs it) are different axes; the citation itself is allowed to
    /// resolve "grounded" here, the provenance column is not.
    #[tokio::test]
    async fn a_grounded_preview_row_never_renders_deterministic_provenance() {
        let corpus_path = camerata_rules::corpus_path();
        let (corpus, errors) = camerata_rules::load_corpus_lenient(&corpus_path).await;
        assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");

        let mut f = finding(
            "camerata.security.taint-sql-injection-go",
            "internal/db.go",
            88,
            "high",
        );
        f.preview = true;
        f.preview_tool = Some("semgrep".to_string());
        let report = report_with(vec![f], vec![]);
        let (rows, _) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &HashMap::new(),
        );

        assert_eq!(
            rows[0].citation_kind, "grounded",
            "sanity: the citation itself resolves grounded via the tool-rule-id mapping"
        );
        assert_eq!(
            rows[0].provenance, "Preview: semgrep",
            "provenance must name the tool, never borrow 'Deterministic' from the grounded \
             citation: {:?}",
            rows[0].provenance
        );
    }

    /// The flip side: a NON-preview, genuinely deterministic floor finding with a grounded
    /// citation still renders "Deterministic" provenance — this fix must not have flipped
    /// the common case.
    #[tokio::test]
    async fn a_non_preview_grounded_finding_still_renders_deterministic_provenance() {
        let corpus_path = camerata_rules::corpus_path();
        let (corpus, errors) = camerata_rules::load_corpus_lenient(&corpus_path).await;
        assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");
        let f = finding("SEC-NO-RAW-SQL-CONCAT-1", "a.py", 1, "critical");
        let report = report_with(vec![f], vec![]);
        let (rows, _) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &HashMap::new(),
        );
        assert_eq!(rows[0].provenance, "Deterministic");
    }

    #[test]
    fn recommended_fix_is_none_not_fabricated_without_a_corpus() {
        let f = finding("AI-CUSTOM-ARCH-RULE-1", "a.rs", 1, "medium");
        let report = report_with(vec![f], vec![]);
        let (rows, _) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &HashMap::new(),
        );
        assert_eq!(
            rows[0].fix, None,
            "must not fabricate a fix when the corpus is absent"
        );
    }

    #[test]
    fn recommended_fix_is_none_when_remediation_is_unauthored() {
        // Every real corpus rule's default option now has authored `remediation` (the corpus-wide
        // authoring passes closed that gap), so hardcoding a real rule id here would stop proving
        // anything the moment that rule got authored. `ruleset_with_unauthored_rule` builds a
        // synthetic single-rule corpus with a real `directive` but `remediation: None`, pinning the
        // fail-safe permanently and independent of corpus authoring state.
        let corpus = camerata_rules::ruleset_with_unauthored_rule("SEC-TEST-UNAUTHORED-1");
        let f = finding("SEC-TEST-UNAUTHORED-1", "a.py", 1, "critical");
        let report = report_with(vec![f], vec![]);
        let (rows, _) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &HashMap::new(),
        );
        assert_eq!(
            rows[0].fix, None,
            "must omit the fix, never fall back to directive, when remediation is unauthored"
        );
    }

    // ── P2: fix_specific column — primary fix, populated from Finding.fix_specific ──────

    #[test]
    fn fix_specific_column_is_populated_from_the_finding() {
        let mut f = finding("ARCH-1", "app/auth/signout/route.ts", 12, "high");
        f.fix_specific = Some(
            "Use `safeInternalPath` from lib/redirect.ts, as app/auth/signin/route.ts does."
                .to_string(),
        );
        let report = report_with(vec![f], vec![]);
        let (rows, _) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &HashMap::new(),
        );
        assert_eq!(
            rows[0].fix_specific.as_deref(),
            Some("Use safeInternalPath from lib/redirect.ts, as app/auth/signin/route.ts does.")
        );
    }

    #[test]
    fn fix_specific_column_is_none_when_never_generated() {
        let f = finding("ARCH-1", "a.rs", 1, "high");
        let report = report_with(vec![f], vec![]);
        let (rows, _) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &HashMap::new(),
        );
        assert_eq!(rows[0].fix_specific, None);
    }

    /// Both fixes land in the workbook — the specific one FIRST (col V), the generic one
    /// second (col W) — same ordering the PDF template renders.
    #[tokio::test]
    async fn fix_specific_and_recommended_fix_both_populate_in_the_workbook() {
        let corpus_path = camerata_rules::corpus_path();
        let (corpus, errors) = camerata_rules::load_corpus_lenient(&corpus_path).await;
        assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");
        let mut f = finding(
            "SUPABASE-RLS-ENABLED-1",
            "supabase/migrations/1.sql",
            1,
            "critical",
        );
        f.captures
            .insert("table".to_string(), "profiles".to_string());
        f.fix_specific = Some("Enable RLS directly on `profiles`.".to_string());
        let report = report_with(vec![f], vec![]);
        let (rows, _) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &HashMap::new(),
        );
        // Plain-text artifacts carry the fix without the markdown backticks.
        assert_eq!(
            rows[0].fix_specific.as_deref(),
            Some("Enable RLS directly on profiles.")
        );
        assert!(rows[0]
            .fix
            .as_deref()
            .is_some_and(|s| s.contains("profiles")));
    }

    /// Fix text reaches the plain-text artifacts (workbook cells, `json/inspection.json`, CSV) as ONE
    /// paragraph per authored paragraph and without markdown backticks: the rule TOML's hard
    /// line wraps are joined and `code` spans lose their backticks.
    #[tokio::test]
    async fn fix_text_is_joined_and_backtick_free_in_workbook_json_and_csv() {
        let (corpus, errors) =
            camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
        assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");
        let mut f = finding(
            "SUPABASE-KEY-SERVICE-ROLE-CLIENT-1",
            "apps/web/.env.production",
            3,
            "critical",
        );
        f.fix_specific = Some(
            "Move the key out of `apps/web/.env.production`\nand rename `VITE_KEY`,\nthen rotate it.\n\nRedeploy."
                .to_string(),
        );
        let report = report_with(vec![f], vec![]);
        let sealed = report.clone().seal();
        let (rows, _) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &HashMap::new(),
        );
        let generic = rows[0].fix.as_deref().expect("authored remediation");
        let specific = rows[0].fix_specific.as_deref().expect("specific fix");
        assert_eq!(
            specific,
            "Move the key out of apps/web/.env.production and rename VITE_KEY, then rotate it.\n\nRedeploy."
        );
        assert!(
            !generic.contains('`') && !generic.contains('\n'),
            "{generic:?}"
        );
        assert!(generic.contains("without a public prefix"), "{generic:?}");
        assert!(generic.contains("sb_secret_"), "{generic:?}");

        // The workbook cell: "What to do here" is the fix written for this code when there is
        // one, joined and backtick free like the JSON.
        let xlsx = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            Some(&corpus),
            &empty_opts(),
        )
        .unwrap();
        let text = cell_by_header(&xlsx, "All problems", "What to do here", 1);
        assert!(!text.contains('`'), "{text:?}");
        assert_eq!(text, specific.to_string());

        // The CSV (derived from the same rows).
        let exports = build_csv_exports(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            Some(&corpus),
            &empty_opts(),
        )
        .unwrap();
        let all = &exports
            .iter()
            .find(|(n, _)| n == "csv/all-findings.csv")
            .unwrap()
            .1;
        let mut rdr = csv::Reader::from_reader(all.as_slice());
        let headers = rdr.headers().unwrap().clone();
        let rec = rdr.records().next().expect("one data row").unwrap();
        for col in ["fix", "fix_specific"] {
            let i = headers.iter().position(|h| h == col).expect(col);
            assert!(!rec[i].contains('`'), "{col}: {:?}", &rec[i]);
        }
    }

    // ── `json/inspection.json` (product export, machine-readable sibling of the workbook) ─────

    // ── Pass-1 W3 (A5.6/A5.2): the kind must survive to json/inspection.json, losslessly ────────

    /// 22d: the release gate compares the All problems sheet with the JSON rows of
    /// `ALL_PROBLEMS_SHEET_KINDS` only, so that list must be exactly the kinds `kind_sheet`
    /// routes to the sheet.
    #[test]
    fn the_gates_sheet_kind_list_matches_the_sheet_routing() {
        use camerata_api_types::audit::{
            ConventionObservedKind, DeviationKind, FindingKind, NoConventionKind, NotAssessedKind,
            NotAssessedReason,
        };
        let kinds: Vec<Option<FindingKind>> = vec![
            None,
            Some(FindingKind::Defect),
            Some(FindingKind::Deviation(DeviationKind {
                deviating_sites: 1,
                assessed_sites: None,
                convention_option_id: None,
                convention_label: String::new(),
                standard_source: None,
                differs_from_default: None,
                following_sites: None,
            })),
            Some(FindingKind::ConventionObserved(ConventionObservedKind {
                convention_option_id: String::new(),
                convention_label: String::new(),
                standard_source: None,
                differs_from_default: None,
                other_places: 0,
                open_places: 0,
                checked_places: None,
            })),
            Some(FindingKind::NoConvention(NoConventionKind {
                observed_options: Vec::new(),
                left_to_client: false,
            })),
            Some(FindingKind::NotAssessed(NotAssessedKind {
                reason: NotAssessedReason::PassFailed,
                reason_detail: String::new(),
            })),
        ];
        for kind in &kinds {
            let tag = FindingKind::tag_or_unspecified(kind.as_ref());
            assert_eq!(
                ALL_PROBLEMS_SHEET_KINDS.contains(&tag),
                kind_sheet_for(kind.as_ref()) == KindSheet::Findings,
                "{tag}"
            );
        }
    }

    fn kinded(mut f: Finding, kind: camerata_api_types::audit::FindingKind) -> Finding {
        f.kind = Some(kind);
        f
    }

    /// req A5.6 — THE W3 end-to-end guarantee: every one of the five kinds (plus the
    /// legacy/unspecified case) reaches `json/inspection.json` INTACT — flat `"kind"` discriminator
    /// and, for a Deviation, the full structured sentence (numerator / denominator /
    /// observed-majority convention) — because json/inspection.json is the grader's input ("the
    /// JSON is just the data structure"); a kind that reached only the PDF would be the
    /// exact B2 defect class behind the hearth 0/12 result.
    ///
    /// FAILS BEFORE THE FIX: `FindingRow` had no kind field, so no `"kind"` key existed in
    /// json/inspection.json at all (verified by the pre-W3 tree: `grep FindingKind crates/` was
    /// empty), and every assertion below had nothing to read.
    #[test]
    fn req_a5_6_every_kind_survives_to_findings_json_losslessly() {
        use camerata_api_types::audit::{
            ConventionObservedKind, DeviationKind, FindingKind, NoConventionKind, NotAssessedKind,
            NotAssessedReason, ObservedOptionUsage,
        };
        // Two places: the number of departures is counted from the rows (#1772).
        let mut departs = finding("ARCH-API-VERSIONING-1", "b.rs", 2, "medium");
        departs.also_locations.push(also_departs());
        let rows = vec![
            kinded(finding("SEC-1", "a.rs", 1, "critical"), FindingKind::Defect),
            kinded(
                departs,
                FindingKind::Deviation(DeviationKind {
                    deviating_sites: 2,
                    assessed_sites: Some(47),
                    convention_option_id: Some("versioned".to_string()),
                    convention_label: "URI-versioned endpoints".to_string(),
                    standard_source: None,
                    differs_from_default: None,
                    following_sites: None,
                }),
            ),
            kinded(
                finding("ARCH-PAGINATION-1", "c.rs", 3, "info"),
                FindingKind::ConventionObserved(ConventionObservedKind {
                    convention_option_id: "cursor".to_string(),
                    convention_label: "Cursor pagination".to_string(),
                    standard_source: None,
                    differs_from_default: None,
                    other_places: 0,
                    open_places: 0,
                    checked_places: None,
                }),
            ),
            kinded(
                finding("ARCH-ERROR-SHAPE-1", "", 0, "info"),
                FindingKind::NoConvention(NoConventionKind {
                    observed_options: vec![
                        ObservedOptionUsage {
                            option_id: "rfc7807".to_string(),
                            label: "RFC 7807 problem+json".to_string(),
                            sites: Some(3),
                        },
                        ObservedOptionUsage {
                            option_id: "ad-hoc".to_string(),
                            label: "Ad-hoc error bodies".to_string(),
                            sites: Some(2),
                        },
                    ],
                    left_to_client: false,
                }),
            ),
            kinded(
                finding("RUST-NO-UNWRAP-1", "", 0, "info"),
                FindingKind::NotAssessed(NotAssessedKind {
                    reason: NotAssessedReason::NoFilesMatched,
                    reason_detail: "no rust files matched this scan's file set".to_string(),
                }),
            ),
            // A legacy row whose producer predates the taxonomy: kind stays None.
            finding("LEGACY-1", "z.rs", 9, "high"),
        ];
        let report = report_with(rows, vec![]);
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        );
        let export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &json,
            &HashMap::new(),
        );
        let v = serde_json::to_value(&export).expect("json/inspection.json serializes");
        let rows = v["findings"].as_array().expect("findings array");
        assert_eq!(rows.len(), 6, "all six rows ship");
        let row_for = |rule: &str| -> &serde_json::Value {
            rows.iter()
                .find(|r| r["rule_id"] == rule)
                .unwrap_or_else(|| panic!("no json/inspection.json row for {rule}"))
        };

        assert_eq!(row_for("SEC-1")["kind"], "defect");

        let dev = row_for("ARCH-API-VERSIONING-1");
        assert_eq!(dev["kind"], "deviation");
        assert_eq!(
            dev["deviating_sites"], 2,
            "numerator is structured, on the row"
        );
        assert_eq!(
            dev["assessed_sites"], 47,
            "denominator is structured, on the row"
        );
        assert_eq!(dev["convention_option_id"], "versioned");
        assert_eq!(
            dev["convention_label"], "URI-versioned endpoints",
            "the observed majority convention is renderable without parsing prose"
        );

        let conv = row_for("ARCH-PAGINATION-1");
        assert_eq!(conv["kind"], "convention_observed");
        assert_eq!(conv["convention_option_id"], "cursor");

        let nc = row_for("ARCH-ERROR-SHAPE-1");
        assert_eq!(nc["kind"], "no_convention");
        let observed = nc["observed_options"].as_array().expect("observed_options");
        assert_eq!(observed.len(), 2);
        assert_eq!(observed[0]["option_id"], "rfc7807");
        assert_eq!(observed[0]["sites"], 3);

        let na = row_for("RUST-NO-UNWRAP-1");
        assert_eq!(na["kind"], "not_assessed");
        assert_eq!(na["reason"], "no_files_matched");

        let legacy = row_for("LEGACY-1");
        assert_eq!(
            legacy["kind"], "unspecified",
            "an absent kind must surface explicitly in json/inspection.json"
        );
        assert_ne!(legacy["kind"], "defect", "never silently a defect");
    }

    /// req A5.2 — the xlsx/findings.json twin of the PDF-side deviation ceiling: a deviation
    /// arriving at `high` exports at `medium` here too (same clamp, same corpus), while a
    /// defect under the same rule keeps `high`. FAILS BEFORE THE FIX: with
    /// `clamp_deviation_severity` absent from `partition_rows`, both exported `high`.
    #[test]
    fn req_a5_2_findings_json_caps_a_deviation_at_medium_but_not_a_defect() {
        use camerata_api_types::audit::{DeviationKind, FindingKind};
        let mut rule = camerata_rules::bare_rule("DEV-RULE-1", "test-fixture");
        rule.default_option = Some("default".to_string());
        rule.options = vec![camerata_rules::RuleOption {
            id: "default".to_string(),
            label: "Default".to_string(),
            directive: "do the right thing".to_string(),
            why: "because".to_string(),
            remediation: Some("Fix the thing.".to_string()),
            finding_headline: None,
            finding_detail: None,
            escalation: None,
            effort: None,
            violates: false,
        }];
        let mut corpus = camerata_rules::RuleSet::default();
        corpus.push(rule);

        let dev = kinded(
            finding("DEV-RULE-1", "a.rs", 1, "high"),
            FindingKind::Deviation(DeviationKind {
                deviating_sites: 1,
                assessed_sites: None,
                convention_option_id: Some("default".to_string()),
                convention_label: "Default".to_string(),
                standard_source: None,
                differs_from_default: None,
                following_sites: None,
            }),
        );
        let defect = kinded(
            finding("DEV-RULE-1", "b.rs", 2, "high"),
            FindingKind::Defect,
        );
        let report = report_with(vec![dev, defect], vec![]);
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &empty_opts(),
        );
        let export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &json,
            &HashMap::new(),
        );
        let v = serde_json::to_value(&export).unwrap();
        let sev_of = |path: &str| -> String {
            v["findings"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["path"] == path)
                .unwrap_or_else(|| panic!("no row for {path}"))["severity"]
                .as_str()
                .unwrap()
                .to_string()
        };
        assert_eq!(
            sev_of("a.rs"),
            "medium",
            "deviation capped at the default ceiling"
        );
        assert_eq!(
            sev_of("b.rs"),
            "high",
            "defect under the same rule untouched"
        );
    }

    /// req A5.6 — minimal workbook render: the All Findings sheet carries a `Kind` column
    /// whose cell is the same stable wire tag json/inspection.json serializes (no layout redesign —
    /// that is Pass 3 work).
    #[test]
    fn req_a5_6_kind_column_renders_in_the_all_findings_sheet() {
        use camerata_api_types::audit::{DeviationKind, FindingKind};
        let dev = kinded(
            finding("DEV-RULE-1", "a.rs", 1, "medium"),
            FindingKind::Deviation(DeviationKind {
                deviating_sites: 2,
                assessed_sites: Some(5),
                convention_option_id: None,
                convention_label: "observed majority".to_string(),
                standard_source: None,
                differs_from_default: None,
                following_sites: None,
            }),
        );
        let legacy = finding("LEGACY-1", "b.rs", 2, "high");
        let report = report_with(vec![dev, legacy], vec![]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        // Cell text is written via the shared-strings table, so that's where a rendered
        // header/cell string is observable in the raw xlsx.
        let shared = read_zip_entry(&bytes, "xl/sharedStrings.xml");
        assert!(shared.contains(">Kind<"), "the Kind header must render");
        assert!(
            shared.contains(">deviation<"),
            "the deviation tag must render in a cell"
        );
        assert!(
            shared.contains(">unspecified<"),
            "a legacy row renders the explicit unspecified tag"
        );
        // And the column sits in the technical band, after the way back.
        let headers = &table_grid(&bytes, "All problems")[0];
        let at = |h: &str| headers.iter().position(|x| x == h).unwrap();
        assert!(at("Kind") > at("Back to Start here"));
    }

    /// `findings_export.findings` must have the same length as the "All Findings" sheet
    /// (sheet2.xml — Index is sheet1) actually written into the xlsx: both are built from
    /// the SAME `partition_rows` call, filtered the same way (`!is_fp`), so this is the
    /// consistency guarantee, not a coincidence. An FP is excluded from both.
    #[test]
    fn findings_export_length_matches_the_all_problems_sheet_row_count() {
        let a = finding("SEC-1", "a.rs", 1, "critical");
        let b = finding("SEC-2", "b.rs", 2, "high");
        let fp = finding("SEC-3", "c.rs", 3, "medium");
        let mut dispositions = HashMap::new();
        dispositions.insert(finding_key(&fp), wire("FalsePositive", "fixture"));
        let report = report_with(vec![a, b, fp], vec![]);
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            None,
            &empty_opts(),
        );
        let xlsx_bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        let findings_export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            None,
            &json,
            &HashMap::new(),
        );

        assert_eq!(
            findings_export.findings.len(),
            2,
            "the FP-dispositioned finding must be excluded, same as the All problems sheet"
        );

        // `<row ` appears once per row, including the header: subtract 1 for it.
        let sheet_xml = read_zip_entry(&xlsx_bytes, &sheet_entry_for(&xlsx_bytes, "All problems"));
        let row_count = sheet_xml.matches("<row ").count();
        assert_eq!(
            row_count.saturating_sub(1),
            findings_export.findings.len(),
            "json/inspection.json row count must match the All problems sheet's actual data rows"
        );
    }

    /// A finding's `fix` field in `json/inspection.json` is exactly `resolve_fix`'s output for the
    /// same rule id + corpus + finding — the same guarantee the xlsx's Recommended Fix column
    /// has, and `null` (never a string), never `directive`, for a rule with no `fix` at all.
    #[tokio::test]
    async fn findings_export_fix_field_matches_resolve_fix() {
        let corpus_path = camerata_rules::corpus_path();
        let (corpus, errors) = camerata_rules::load_corpus_lenient(&corpus_path).await;
        assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");
        let mut f = finding(
            "SUPABASE-RLS-ENABLED-1",
            "supabase/migrations/1.sql",
            1,
            "critical",
        );
        f.captures
            .insert("table".to_string(), "profiles".to_string());
        let report = report_with(vec![f.clone()], vec![]);
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &empty_opts(),
        );
        let findings_export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &json,
            &HashMap::new(),
        );
        let expected =
            crate::report_export::resolve_fix("SUPABASE-RLS-ENABLED-1", Some(&corpus), &f, None);
        assert!(
            expected.is_some(),
            "fixture rule must have authored remediation"
        );
        // Same authored text, in the plain-text form (no markdown backticks) the workbook uses.
        assert_eq!(
            findings_export.findings[0].fix,
            expected.map(|s| crate::report_export::fix_text::plain(&s))
        );
    }

    #[test]
    fn findings_export_fix_field_is_null_when_remediation_is_unauthored() {
        // Same rationale as `recommended_fix_is_none_when_remediation_is_unauthored` above: every
        // real corpus rule is now authored, so a synthetic single-rule corpus (via
        // `ruleset_with_unauthored_rule`) is the only way to permanently pin the "unauthored
        // remediation serializes as JSON null" fail-safe, independent of corpus authoring state.
        let corpus = camerata_rules::ruleset_with_unauthored_rule("SEC-TEST-UNAUTHORED-1");
        let f = finding("SEC-TEST-UNAUTHORED-1", "a.py", 1, "critical");
        let report = report_with(vec![f], vec![]);
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &empty_opts(),
        );
        let findings_export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &json,
            &HashMap::new(),
        );
        assert_eq!(findings_export.findings[0].fix, None);
        let serialized = serde_json::to_value(&findings_export.findings[0]).unwrap();
        assert_eq!(
            serialized.get("fix"),
            Some(&serde_json::Value::Null),
            "an unauthored fix must serialize as JSON null, not be dropped from the object"
        );
    }

    /// P2: `json/inspection.json` must carry `fix_specific` and place it BEFORE `fix` in the
    /// serialized object — the same primary-then-secondary ordering as the xlsx columns and
    /// the PDF template. `serde_json::Value`'s map does not preserve field order (it's a
    /// `BTreeMap` without the `preserve_order` feature), so this asserts on the serialized
    /// STRING, which a derived `Serialize` always emits in struct declaration order.
    #[test]
    fn findings_export_carries_fix_specific_before_fix() {
        let mut f = finding("ARCH-1", "app/auth/signout/route.ts", 12, "high");
        f.fix_specific = Some("Use `safeInternalPath` from lib/redirect.ts.".to_string());
        let report = report_with(vec![f], vec![]);
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        );
        let findings_export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &json,
            &HashMap::new(),
        );
        assert_eq!(
            findings_export.findings[0].fix_specific.as_deref(),
            Some("Use safeInternalPath from lib/redirect.ts.")
        );
        let serialized = serde_json::to_string(&findings_export.findings[0]).unwrap();
        let fix_specific_idx = serialized
            .find("\"fix_specific\":")
            .expect("fix_specific key must be present");
        let fix_idx = serialized
            .find("\"fix\":")
            .expect("fix key must be present");
        assert!(
            fix_specific_idx < fix_idx,
            "fix_specific must be serialized BEFORE fix, got: {serialized}"
        );
    }

    /// The top-level JSON object has exactly the documented shape: `provenance`, `summary`,
    /// `findings`.
    #[test]
    fn findings_export_json_shape_has_provenance_summary_and_findings_keys() {
        let f = finding("SEC-1", "a.rs", 1, "high");
        let report = report_with(vec![f], vec![]);
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        );
        let findings_export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &json,
            &HashMap::new(),
        );
        let v = serde_json::to_value(&findings_export).expect("must serialize");
        assert!(v.get("provenance").is_some(), "{v:?}");
        assert!(v.get("summary").is_some(), "{v:?}");
        assert!(
            v.get("findings").and_then(|f| f.as_array()).is_some(),
            "{v:?}"
        );
    }

    // ── Degenerate inputs must never panic ─────────────────────────────────────

    #[test]
    fn findings_export_zero_findings_is_empty_and_serializes_cleanly() {
        let report = report_with(vec![], vec![]);
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        );
        let findings_export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &json,
            &HashMap::new(),
        );
        assert!(findings_export.findings.is_empty());
        let bytes = serde_json::to_vec_pretty(&findings_export)
            .expect("zero findings must still serialize to valid JSON");
        assert!(!bytes.is_empty());
    }

    #[test]
    fn findings_export_all_false_positive_produces_an_empty_findings_array() {
        let f1 = finding("SEC-1", "a.rs", 1, "critical");
        let f2 = finding("SEC-2", "b.rs", 2, "high");
        let mut dispositions = HashMap::new();
        dispositions.insert(finding_key(&f1), wire("FalsePositive", "fixture"));
        dispositions.insert(finding_key(&f2), wire("FalsePositive", "fixture"));
        let report = report_with(vec![f1, f2], vec![]);
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            None,
            &empty_opts(),
        );
        let findings_export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            None,
            &json,
            &HashMap::new(),
        );
        assert!(
            findings_export.findings.is_empty(),
            "all-FP input must yield an empty findings array, not panic"
        );
        serde_json::to_vec_pretty(&findings_export)
            .expect("all-FP input must still serialize to valid JSON");
    }

    // ── W3 (2026-09-30): the plain-language headline must reach JSON + xlsx, not just the
    // PDF ──────────────────────────────────────────────────────────────────────────────

    /// A single-rule synthetic corpus whose default option carries an AUTHORED, plain-language
    /// `finding_headline`/`finding_detail` pair — the same P4 mechanism `resolve_floor_finding_
    /// text` reads. Built via `bare_rule` + `RuleSet::push` (the general escape hatch, per its
    /// own doc comment) rather than `ruleset_with_unauthored_rule`, which deliberately leaves
    /// both fields `None`.
    fn ruleset_with_authored_floor_headline(
        rule_id: &str,
        headline: &str,
        detail: &str,
    ) -> camerata_rules::RuleSet {
        let mut rule = camerata_rules::bare_rule(rule_id, "test-fixture");
        rule.options = vec![camerata_rules::RuleOption {
            id: "default".to_string(),
            label: "Default".to_string(),
            directive: format!("Test-fixture detection directive for {rule_id}."),
            why: "Test-fixture rationale.".to_string(),
            remediation: None,
            finding_headline: Some(headline.to_string()),
            finding_detail: Some(detail.to_string()),
            escalation: None,
            effort: None,
            violates: false,
        }];
        rule.default_option = Some("default".to_string());
        let mut set = camerata_rules::RuleSet::default();
        set.push(rule);
        set
    }

    /// W3: a floor finding whose raw `Finding::detail` is internal, imperative gate prose
    /// ("Deny …") must export its AUTHORED plain-language headline in BOTH `json/inspection.json`
    /// and the xlsx's "Headline" column — the exact same rewrite the PDF already applies via
    /// `client_headline_and_detail` — never the raw gate directive. The raw text must still be
    /// recoverable (completeness): it stays verbatim in `FindingRow::detail`/the "Detail"
    /// column.
    #[test]
    fn findings_export_and_xlsx_headline_use_the_plain_language_rewrite_not_raw_rule_text() {
        const AUTHORED_HEADLINE: &str = "A live secret key is committed to this repository.";
        const AUTHORED_DETAIL: &str =
            "A live secret key is committed to this repository and must be rotated.";
        const RAW_GATE_TEXT: &str = "Deny writing a file whose path marks it as secret-bearing.";

        let corpus = ruleset_with_authored_floor_headline(
            "SEC-TEST-HEADLINE-1",
            AUTHORED_HEADLINE,
            AUTHORED_DETAIL,
        );
        let mut f = finding("SEC-TEST-HEADLINE-1", "a.env", 1, "critical");
        f.detail = RAW_GATE_TEXT.to_string();
        let report = report_with(vec![f], vec![]);
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &empty_opts(),
        );
        let findings_export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &json,
            &HashMap::new(),
        );
        let xlsx_bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &empty_opts(),
        )
        .unwrap();

        assert_eq!(
            findings_export.findings.len(),
            1,
            "fixture must produce exactly one exported finding"
        );
        let exported_headline = &findings_export.findings[0].headline;
        assert_eq!(
            exported_headline, AUTHORED_HEADLINE,
            "json/inspection.json headline must be the authored plain-language rewrite, not the raw \
             gate directive, got: {exported_headline:?}"
        );
        assert!(
            !exported_headline.starts_with("Deny"),
            "json/inspection.json headline must never be the raw gate directive verbatim"
        );
        // C4-P2: the DETAIL column goes through the SAME plain-language rewrite as the
        // headline — before this fix, `json/inspection.json`'s `detail` carried `RAW_GATE_TEXT`
        // verbatim (the PDF's `CuratedSiteJson::detail` already rewrote it; only the headline
        // was fixed in a prior cycle), so a floor rule's authored `finding_detail` template
        // rewrote cleanly in the PDF while the product export still printed internal gate
        // prose for the IDENTICAL finding. `FindingRow::detail` is no longer an
        // "internal-completeness, raw on purpose" field — the raw `finding.detail` lives only
        // on the underlying `Finding`, never re-exported verbatim here.
        assert_eq!(findings_export.findings[0].detail, AUTHORED_DETAIL);
        assert!(
            !findings_export.findings[0].detail.starts_with("Deny"),
            "json/inspection.json detail must never be the raw gate directive verbatim"
        );

        // "All Findings" is the second worksheet added (after Index) -> sheet2.xml; row 1 is
        // the header, so the finding lands on row 2. Column B is "Headline" (index 1), column
        // U is "Detail" (index 20) per the `HEADERS` array. Resolve through the shared-string
        // pool (`cell_text`) rather than a whole-workbook substring search, so this pins which
        // COLUMN the rewrite landed in.
        let headline_cell = cell_by_header(&xlsx_bytes, "All problems", "Problem", 1);
        assert_eq!(
            headline_cell, AUTHORED_HEADLINE,
            "xlsx Headline column must carry the same plain-language rewrite, got: {headline_cell:?}"
        );
        assert!(
            !headline_cell.starts_with("Deny"),
            "xlsx Headline column must never be the raw gate directive verbatim"
        );
        let detail_cell = cell_by_header(&xlsx_bytes, "All problems", "More detail", 1);
        assert_eq!(
            detail_cell, AUTHORED_DETAIL,
            "xlsx Detail column must carry the same plain-language rewrite as the PDF, got: \
             {detail_cell:?}"
        );
        assert!(
            !detail_cell.starts_with("Deny"),
            "xlsx Detail column must never be the raw gate directive verbatim"
        );
    }

    /// General guard (not fixture-specific): across a MIX of findings — one whose rule has an
    /// authored plain-language template and one whose rule the corpus doesn't know at all (so
    /// it falls back to the pre-P4 `defect_headline`-over-`detail` derivation) — no exported
    /// headline in `json/inspection.json` may begin with an internal imperative rule-text pattern.
    /// This pins the CLASS of bug (any floor rule's raw directive leaking as a client-facing
    /// headline), not one specific rule id or wording.
    #[test]
    fn no_findings_export_headline_matches_the_imperative_rule_text_pattern() {
        let corpus = ruleset_with_authored_floor_headline(
            "SEC-TEST-HEADLINE-2",
            "A vendor API token is exposed in this file.",
            "Rotate the token and move it to a secret manager.",
        );
        let mut authored = finding("SEC-TEST-HEADLINE-2", "a.py", 3, "high");
        authored.detail =
            "Require that secret values never be committed to source control.".to_string();
        // No corpus entry at all for this rule id — exercises the pre-P4 fallback path, whose
        // own `detail` (via the shared `finding()` helper) is not itself imperative, same as
        // any real AI-tier finding's house-convention prose.
        let unauthored = finding("SEC-TEST-NOT-IN-CORPUS-1", "b.py", 4, "medium");

        let report = report_with(vec![authored, unauthored], vec![]);
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &empty_opts(),
        );
        let findings_export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &json,
            &HashMap::new(),
        );

        const IMPERATIVE_PREFIXES: &[&str] =
            &["Deny ", "Require ", "Disallow ", "Forbid ", "Enforce "];
        for row in &findings_export.findings {
            assert!(
                !IMPERATIVE_PREFIXES
                    .iter()
                    .any(|p| row.headline.starts_with(p)),
                "json/inspection.json headline must never start with an internal imperative rule-text \
                 pattern, got: {:?}",
                row.headline
            );
        }
    }

    // ── Conditional formatting / autofilter / freeze panes are actually applied ────

    #[test]
    fn problem_sheets_carry_autofilter_freeze_and_the_decision_flag() {
        let mut f = finding("SEC-1", "a.rs", 1, "high");
        f.needs_review = true;
        let report = report_with(vec![f], vec![]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        assert!(
            any_worksheet_xml_containing(&bytes, "<autoFilter"),
            "at least one findings sheet must carry an autofilter"
        );
        assert!(
            any_worksheet_xml_containing(&bytes, "state=\"frozen\""),
            "at least one findings sheet must freeze its header row"
        );
        assert!(
            column_by_header(&bytes, "All problems", "Needs a decision")
                .iter()
                .any(|c| c == "Yes"),
            "the needs-a-decision flag must be present"
        );
    }

    // ── Degenerate inputs must never panic ─────────────────────────────────────

    #[test]
    fn zero_findings_produces_a_sane_workbook_without_panicking() {
        let report = report_with(vec![], vec![]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .expect("zero findings must not fail the export");
        assert_eq!(&bytes[0..2], b"PK");
    }

    #[test]
    fn all_false_positive_findings_produce_a_sane_workbook() {
        let f1 = finding("SEC-1", "a.rs", 1, "critical");
        let f2 = finding("SEC-2", "b.rs", 2, "high");
        let mut dispositions = HashMap::new();
        dispositions.insert(finding_key(&f1), wire("FalsePositive", "fixture"));
        dispositions.insert(finding_key(&f2), wire("FalsePositive", "fixture"));
        let report = report_with(vec![f1, f2], vec![]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            None,
            &empty_opts(),
        )
        .expect("all-FP input must not fail the export");
        assert_eq!(&bytes[0..2], b"PK");
        let workbook_xml = read_zip_entry(&bytes, "xl/workbook.xml");
        // No real problems survive, but All problems/Ruled out/Dependencies/Rules checked/
        // Start here must still exist.
        assert!(workbook_xml.contains("name=\"All problems\""));
        assert!(workbook_xml.contains("name=\"Ruled out\""));
    }

    #[test]
    fn no_dependency_findings_produces_a_sane_workbook() {
        let f = finding("SEC-1", "a.rs", 1, "low");
        let report = report_with(vec![f], vec![]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .expect("no-dependency-findings input must not fail the export");
        assert_eq!(&bytes[0..2], b"PK");
    }

    #[test]
    fn missing_directive_leaves_fix_empty_across_a_full_workbook_build() {
        // No corpus at all -> every rule's fix is empty; must not fail or fabricate.
        let f = finding("SEC-1", "a.rs", 1, "medium");
        let report = report_with(vec![f], vec![]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .expect("missing-directive input must not fail the export");
        assert_eq!(&bytes[0..2], b"PK");
    }

    // ── Sheet-name sanitization ─────────────────────────────────────────────────

    #[test]
    fn sanitize_sheet_name_strips_reserved_characters_and_truncates() {
        let mut used = HashSet::new();
        let name = sanitize_sheet_name("Supa/base:RLS*[test]?", &mut used);
        assert!(!name.chars().any(|c| "[]:*?/\\".contains(c)));
    }

    #[test]
    fn sanitize_sheet_name_dedupes_collisions() {
        let mut used = HashSet::new();
        let a = sanitize_sheet_name("Security", &mut used);
        let b = sanitize_sheet_name("Security", &mut used);
        assert_ne!(a, b);
        assert!(b.ends_with(" (2)"));
    }

    // ── C3-6: one bucket computation, shared by every artifact ───────────────────────

    /// The three export artifacts (PDF, xlsx, `json/inspection.json`) each used to bucket a finding
    /// independently: `build_report_json`'s matrix pass applied `is_informational`/
    /// `is_uncited_ai_finding` BEFORE `matrix_bucket`, but this module's `partition_rows`
    /// called `matrix_bucket` directly with no such gate at all — a hedged (`needs-review`)
    /// row the PDF/JSON correctly held out of do_now/do_next/plan could still land in an
    /// action tier in the xlsx, and the three artifacts' bucket counts could disagree (a real
    /// run showed a JSON 5/10/26 split plus 6 held for review against an xlsx 7/8/32 split —
    /// exactly the 6 hedged rows the xlsx had no gate to hold back). `effective_bucket` (C3-6)
    /// is now the ONE function every artifact calls: this pins the fix — every row's bucket
    /// label is identical across the JSON matrix and the xlsx `FindingRow`, the aggregate
    /// counts per bucket match exactly, and the hedged row never lands in an action bucket in
    /// EITHER artifact. No finding is dropped by the fix (over-tell, never under-tell) — the
    /// hedged row still ships, just consistently routed to `held` (C5-4) everywhere.
    #[test]
    fn bucket_labels_and_counts_are_identical_across_json_and_xlsx() {
        let critical = finding("SEC-CRIT-1", "src/a.rs", 1, "critical");
        let high_no_effort = finding("SEC-HIGH-1", "src/b.rs", 2, "high");
        let mut high_low_effort = finding("SEC-HIGH-2", "src/c.rs", 3, "high");
        high_low_effort.effort = Some("low".to_string());
        let medium = finding("SEC-MED-1", "src/d.rs", 4, "medium");
        let mut hedged_low = finding("SEC-HEDGED-1", "src/e.rs", 5, "low");
        hedged_low.confidence = Some("needs-review".to_string());

        let findings = vec![
            critical,
            high_no_effort,
            high_low_effort,
            medium,
            hedged_low,
        ];
        let rule_ids = vec![
            "SEC-CRIT-1",
            "SEC-HIGH-1",
            "SEC-HIGH-2",
            "SEC-MED-1",
            "SEC-HEDGED-1",
        ];
        let report = report_with(findings, rule_ids);
        let dispositions = HashMap::new();
        let opts = empty_opts();

        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            None,
            &opts,
        );
        let (rows, _dep) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            None,
            &opts.chosen_options,
        );
        let live_rows: Vec<&FindingRow> = rows.iter().filter(|r| !r.is_fp).collect();

        assert_eq!(
            live_rows.len(),
            5,
            "no finding may be dropped from the xlsx partition"
        );

        // The JSON side's (rule_id, repo, path, line) -> bucket map, read off `matrix`.
        let mut json_bucket: HashMap<(String, String, String, usize), String> = HashMap::new();
        for f in json
            .matrix
            .do_now
            .iter()
            .chain(json.matrix.do_next.iter())
            .chain(json.matrix.plan.iter())
            .chain(json.matrix.accepted.iter())
            .chain(json.matrix.informational.iter())
            .chain(json.matrix.held.iter())
        {
            json_bucket.insert(
                (f.rule_id.clone(), f.repo.clone(), f.path.clone(), f.line),
                f.bucket.clone(),
            );
        }
        assert_eq!(
            json_bucket.len(),
            5,
            "no finding may be dropped from the JSON matrix either"
        );

        for row in &live_rows {
            let key = (
                row.rule_id.clone(),
                row.repo.clone(),
                row.path.clone(),
                row.line,
            );
            let expected = json_bucket
                .get(&key)
                .unwrap_or_else(|| panic!("row {key:?} is missing from the JSON matrix"));
            assert_eq!(
                &row.bucket, expected,
                "xlsx and JSON must compute the SAME bucket for {key:?}"
            );
        }

        // Aggregate counts must match exactly, bucket by bucket — this is the fix for the
        // three artifacts disagreeing on bucket COUNTS, not just individual labels.
        for (bucket, expected_count) in [
            ("do_now", json.matrix.do_now.len()),
            ("do_next", json.matrix.do_next.len()),
            ("plan", json.matrix.plan.len()),
            ("accepted", json.matrix.accepted.len()),
            ("informational", json.matrix.informational.len()),
            ("held", json.matrix.held.len()),
        ] {
            let actual = live_rows.iter().filter(|r| r.bucket == bucket).count();
            assert_eq!(
                actual, expected_count,
                "xlsx and JSON must agree on the {bucket} count"
            );
        }

        // Expected shape for THIS fixture: 3 do_now (critical, high/low-effort and high/no-effort:
        // owner ruling 2026-11-16, a high problem with no estimate is First), 0 do_next, 1 plan
        // (medium), 1 held (C5-4: the hedged low), 0 accepted, 0 informational (a calibration
        // hedge never lands there any more).
        assert_eq!(json.matrix.do_now.len(), 3);
        assert_eq!(json.matrix.do_next.len(), 0);
        assert_eq!(json.matrix.plan.len(), 1);
        assert_eq!(json.matrix.accepted.len(), 0);
        assert_eq!(json.matrix.informational.len(), 0);
        assert_eq!(json.matrix.held.len(), 1);

        // The hedged row is NEVER in an action bucket, in EITHER artifact.
        let hedged_key = (
            "SEC-HEDGED-1".to_string(),
            "owner/repo".to_string(),
            "src/e.rs".to_string(),
            5,
        );
        assert_eq!(
            json_bucket.get(&hedged_key).map(String::as_str),
            Some("held"),
            "the hedged finding must route to held (C5-4) in the JSON matrix"
        );
        let hedged_row = live_rows
            .iter()
            .find(|r| r.rule_id == "SEC-HEDGED-1")
            .expect("the hedged row must still be present — never dropped, only re-bucketed");
        assert_eq!(hedged_row.bucket, "held");
        assert_ne!(hedged_row.bucket, "do_now");
        assert_ne!(hedged_row.bucket, "do_next");

        // The PDF template reads the SAME precomputed grid — `d.priority_grid` (built from this
        // exact `matrix` by `build_priority_grid`) — never a second, independent
        // severity-to-bucket pass of its own. (It prints no per-place disposition label.)
        let template = include_str!("../templates/audit_report.typ");
        assert!(
            template.contains("d.priority_grid"),
            "the template must render the grid derived from `matrix`, not recompute buckets"
        );
    }

    /// Within a bucket, ordering is now severity THEN provenance tier (C3-6 item 3): a
    /// deterministic/security-grounded finding ranks ahead of an ungrounded advisory one of
    /// the SAME severity, so a security-floor medium never prints after an architecture/
    /// advisory medium just because of scan/insertion order. Checked in BOTH the JSON
    /// matrix's `plan` vector and the xlsx row order — same comparator, same answer. The two
    /// findings are deliberately given paths that sort the WRONG way alphabetically (the
    /// architecture finding's path sorts first) and are inserted architecture-before-security,
    /// so a passing test can only mean the provenance-tier sort actually fired, not an
    /// accidental path or insertion-order match.
    #[tokio::test]
    async fn security_deterministic_finding_orders_before_architecture_advisory_at_the_same_severity(
    ) {
        let corpus_path = camerata_rules::corpus_path();
        let (corpus, errors) = camerata_rules::load_corpus_lenient(&corpus_path).await;
        assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");

        // Not in the corpus at all -> resolves to an "advisory" citation (architecture/stance
        // observation, no grounded standard behind it).
        let architecture = finding("ARCH-STANCE-DEMO-1", "src/a-arch.rs", 9, "medium");
        // A real, grounded corpus rule (used elsewhere as the RLS class's own grounding rule)
        // -> resolves to a "grounded" citation.
        let security = finding("SUPABASE-RLS-ENABLED-1", "src/z-sec.rs", 1, "medium");
        let report = report_with(
            vec![architecture, security],
            vec!["ARCH-STANCE-DEMO-1", "SUPABASE-RLS-ENABLED-1"],
        );
        let dispositions = HashMap::new();
        let opts = empty_opts();

        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            Some(&corpus),
            &opts,
        );
        assert_eq!(
            json.matrix.plan.len(),
            2,
            "both medium findings land in plan"
        );
        assert_eq!(
            json.matrix.plan[0].rule_id, "SUPABASE-RLS-ENABLED-1",
            "the grounded/security finding must sort before the ungrounded/architecture one"
        );
        assert_eq!(json.matrix.plan[1].rule_id, "ARCH-STANCE-DEMO-1");

        let (rows, _dep) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            Some(&corpus),
            &opts.chosen_options,
        );
        let plan_rows: Vec<&FindingRow> = rows.iter().filter(|r| r.bucket == "plan").collect();
        assert_eq!(plan_rows.len(), 2);
        assert_eq!(
            plan_rows[0].rule_id, "SUPABASE-RLS-ENABLED-1",
            "the xlsx row order must match the JSON matrix's within-bucket order"
        );
        assert_eq!(plan_rows[1].rule_id, "ARCH-STANCE-DEMO-1");
    }

    // ── C4-P2: artifact consistency (hedge reconciliation, AI-tier citation/category/title,
    // detail rewrite, cross-artifact equality gate) ──────────────────────────────────────

    /// Whether `typst` is on PATH — mirrors `report_export`'s own `which_typst` gate (that
    /// helper is private to its own test module, so this is a small local copy) so the
    /// cross-artifact test below can exercise a REAL PDF compile where possible without
    /// failing in an environment that never installed the binary.
    fn typst_available() -> bool {
        camerata_test_env::typst_on_path()
    }

    /// C4-P2: an AI-tier finding with no corpus entry of its own, classified via the P3
    /// fallback (`classify_ai_finding`) into a known defect class, must carry the IDENTICAL
    /// citation (the class's sources, labelled as a related standard since H5), a
    /// human-readable title (never the bare invented rule id), and its real semantic category
    /// (never a mangled rule-id-token key) across `json/inspection.json`, the xlsx workbook, and the
    /// PDF's curated-findings data — and the category scorecard must count it as a checked rule. This is the general class behind the "AI-tier critical is
    /// uncited in json/xlsx while the PDF prints a different rule's citation under a mangled
    /// category with 0 rules checked" bug.
    #[tokio::test]
    async fn ai_tier_finding_citation_title_and_category_are_consistent_and_grounded() {
        let corpus_path = camerata_rules::corpus_path();
        let (corpus, errors) = camerata_rules::load_corpus_lenient(&corpus_path).await;
        assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");

        let mut f = finding(
            "AI-RLS-GAP-CUSTOM-7",
            "supabase/functions/orders/index.ts",
            42,
            "critical",
        );
        f.category = Some("rls-policy".to_string());
        f.detail = "Cross-tenant row level security gap: the orders table has no RLS policy, \
                     so any authenticated user can read every tenant's rows."
            .to_string();
        let report = report_with(vec![f], vec![]);
        let dispositions = HashMap::new();
        let opts = empty_opts();

        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            Some(&corpus),
            &opts,
        );
        let findings_export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            Some(&corpus),
            &json,
            &HashMap::new(),
        );
        let xlsx_bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            Some(&corpus),
            &opts,
        )
        .unwrap();

        // The known grounding rule's own citation/title — the SAME real corpus entry every
        // artifact must end up citing for this finding.
        let grounding_citation =
            crate::report_export::resolve_citation("SUPABASE-RLS-ENABLED-1", None, Some(&corpus));
        assert_eq!(grounding_citation.kind, "grounded");
        let grounding_title = corpus
            .get_by_id("SUPABASE-RLS-ENABLED-1")
            .expect("fixture assumes SUPABASE-RLS-ENABLED-1 exists in the real corpus")
            .title
            .clone();

        assert_eq!(
            json.curated_findings.len(),
            1,
            "the AI-tier finding must survive the P3 citation gate into the curated set"
        );
        let group = &json.curated_findings[0];
        // H5: the class's sources, labelled as a related standard (a keyword match is not a
        // rule check) — see `report_export::RELATED_STANDARD_LABEL_PREFIX`.
        assert_eq!(
            group.citation.label,
            format!(
                "{}{}",
                crate::report_export::RELATED_STANDARD_LABEL_PREFIX,
                grounding_citation.label
            ),
            "the group header's citation must be the P3 class's sources as a related standard, \
             not advisory"
        );
        assert_eq!(group.citation.kind, "related");
        assert_eq!(
            group.citation.sources.len(),
            grounding_citation.sources.len()
        );
        assert_ne!(
            group.title, "AI-RLS-GAP-CUSTOM-7",
            "an AI-tier group's title must never be the model's own invented rule id repeated"
        );
        assert_eq!(
            group.title, grounding_title,
            "an AI-tier group grounded via the P3 class fallback should borrow that class's own \
             human-readable corpus title"
        );
        assert_eq!(group.sites.len(), 1);
        assert_eq!(
            group.sites[0].citation.label, group.citation.label,
            "the site's OWN citation must match the group header rendered next to it — never a \
             different (category-neighbor) citation"
        );

        assert_eq!(findings_export.findings.len(), 1);
        let row = &findings_export.findings[0];
        assert_eq!(
            row.citation_label, group.citation.label,
            "json/inspection.json citation_label must be byte-identical to the PDF's curated-site citation"
        );
        assert_eq!(
            row.category, "Sign-in and permissions",
            "an AI-tier finding's area must come from its semantic `category` field"
        );

        let cat_row = json
            .scorecard
            .rows
            .iter()
            .find(|r| r.category == "Sign-in and permissions")
            .expect("the area must appear in the scorecard");
        assert_eq!(cat_row.critical, 1);
        assert!(
            cat_row.audited_rules >= 1,
            "a category with >= 1 finding must show >= 1 rules checked, got {}",
            cat_row.audited_rules
        );

        // The xlsx row must carry the SAME citation label and category, in the columns the
        // design doc assigns them (Category = col G, index 6; Citation = col P, index 15).
        let category_cell = cell_by_header(&xlsx_bytes, "All problems", "Area", 1);
        assert_eq!(category_cell, "Sign-in and permissions");
        let citation_cell = cell_by_header(&xlsx_bytes, "All problems", "Standard cited", 1);
        assert_eq!(citation_cell, group.citation.label);
    }

    /// C4-P2: the three "how many of these findings are hedged" signals — the executive
    /// summary's `held_for_review` count, the number of exported rows with `needs_review ==
    /// true`, and the number with `confidence == "needs-review"` — must all agree on a built
    /// report. Before this fix they could legitimately disagree: `held_for_review` (the
    /// informational-bucket count) folds in THREE signals besides calibration doubt (an
    /// `info`-severity note, a testing-style deviation with no corpus, an absence-type stance
    /// rule) that never touched the raw `needs_review`/`confidence` fields, so a row held for
    /// one of those OTHER reasons exported `needs_review: false` / `confidence: "high"` even
    /// while sitting in the bucket the narrative calls "held for a human reviewer's judgment
    /// call".
    #[test]
    fn hedge_counts_held_needs_review_and_confidence_agree_on_a_built_report() {
        // f1: an ordinary curated critical — never hedged, never informational.
        let f1 = finding("SEC-CRITICAL-1", "a.rs", 1, "critical");

        // f2: calibration itself flagged doubt (§2c) — the one signal that already touched the
        // raw fields before this fix.
        let mut f2 = finding("AI-DOUBTFUL-1", "b.rs", 2, "medium");
        f2.confidence = Some("needs-review".to_string());
        f2.needs_review = true;

        // f3: a testing-style deviation in a repo below the test-corpus threshold (§2d) — NOT
        // a confidence signal; `report_with` defaults `test_file_count` to 0.
        let mut f3 = finding("STYLE-TEST-NAMING-1", "c_test.rs", 3, "medium");
        f3.category = Some("testing-style".to_string());

        // f4: an `info`-severity note — also NOT a confidence signal.
        let f4 = finding("INFO-NOTE-1", "d.rs", 4, "info");

        let report = report_with(vec![f1, f2, f3, f4], vec![]);
        let dispositions = HashMap::new();
        let opts = empty_opts();
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            None,
            &opts,
        );
        let findings_export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            None,
            &json,
            &HashMap::new(),
        );

        assert_eq!(
            json.executive_summary.held_for_review, 3,
            "f2 (calibration doubt), f3 (testing-style, no corpus) and f4 (info) must all be held"
        );
        let needs_review_count = findings_export
            .findings
            .iter()
            .filter(|r| r.needs_review)
            .count();
        let confidence_needs_review_count = findings_export
            .findings
            .iter()
            .filter(|r| r.confidence == "needs-review")
            .count();
        assert_eq!(
            needs_review_count, 3,
            "exported needs_review==true count must match held_for_review"
        );
        assert_eq!(
            confidence_needs_review_count, 3,
            "exported confidence==\"needs-review\" count must match held_for_review"
        );
        assert_eq!(json.executive_summary.held_for_review, needs_review_count);
        assert_eq!(needs_review_count, confidence_needs_review_count);

        // The reconciled biconditional: a row with confidence == "needs-review" and
        // needs_review == false (or vice versa) is impossible.
        for row in &findings_export.findings {
            assert_eq!(
                row.confidence == "needs-review",
                row.needs_review,
                "confidence/needs_review must never disagree, got confidence={:?} \
                 needs_review={} for {}",
                row.confidence,
                row.needs_review,
                row.rule_id
            );
        }

        // f3/f4 specifically: informational for a NON-confidence reason, yet must still export
        // hedged — the exact "two informational rows are confidence=high/unhedged" bug.
        let style_row = findings_export
            .findings
            .iter()
            .find(|r| r.rule_id == "STYLE-TEST-NAMING-1")
            .expect("f3 must be exported");
        assert!(
            style_row.needs_review && style_row.confidence == "needs-review",
            "a testing-style-held row must export hedged even though calibration never set its \
             raw confidence"
        );
        let info_row = findings_export
            .findings
            .iter()
            .find(|r| r.rule_id == "INFO-NOTE-1")
            .expect("f4 must be exported");
        assert!(
            info_row.needs_review && info_row.confidence == "needs-review",
            "an info-severity-held row must export hedged even though calibration never set its \
             raw confidence"
        );
    }

    /// General guard (not fixture-specific), mirroring
    /// `no_findings_export_headline_matches_the_imperative_rule_text_pattern` above for the
    /// `detail` column: across a mix of findings, no exported `detail` in `json/inspection.json` may
    /// begin with an internal imperative gate verb. Before C4-P2, `detail` was NEVER rewritten
    /// (only `headline` was, in a prior cycle) — this pins the fix at the same generality as
    /// the existing headline test, using the task's own anchor pattern.
    #[test]
    fn no_findings_export_detail_matches_the_imperative_rule_text_pattern() {
        let corpus = ruleset_with_authored_floor_headline(
            "SEC-TEST-HEADLINE-3",
            "A vendor API token is exposed in this file.",
            "Rotate the token and move it to a secret manager.",
        );
        let mut authored = finding("SEC-TEST-HEADLINE-3", "a.py", 3, "high");
        authored.detail =
            "Require that secret values never be committed to source control.".to_string();
        // No corpus entry at all — exercises the pre-P4 fallback path, whose own `detail` (via
        // the shared `finding()` helper) is not itself imperative, same as any real AI-tier
        // finding's house-convention prose.
        let unauthored = finding("SEC-TEST-NOT-IN-CORPUS-2", "b.py", 4, "medium");

        let report = report_with(vec![authored, unauthored], vec![]);
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &empty_opts(),
        );
        let findings_export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &json,
            &HashMap::new(),
        );

        let imperative = regex::Regex::new(r"^\s*(Deny|Require|Disallow|Forbid|Enforce)\b")
            .expect("imperative-gate-verb pattern must compile");
        for row in &findings_export.findings {
            assert!(
                !imperative.is_match(&row.headline),
                "json/inspection.json headline must never start with an internal imperative rule-text \
                 pattern, got: {:?}",
                row.headline
            );
            assert!(
                !imperative.is_match(&row.detail),
                "json/inspection.json detail must never start with an internal imperative rule-text \
                 pattern, got: {:?}",
                row.detail
            );
        }
    }

    /// C4-P2's durable fix: the cross-artifact EQUALITY GATE. For the SAME finding, citation
    /// label, detail, severity, bucket, and hedge state must be byte-identical across
    /// `json/inspection.json` and the xlsx workbook — and the PDF's curated-findings data (what the
    /// template actually renders) must carry those same values too, never a value the
    /// template or a renderer recomputed independently. This is the test that stops the whole
    /// "three renderers, three answers" bug family from recurring: any future change that
    /// makes one artifact drift from the other two fails HERE, not in a client's hands.
    #[tokio::test]
    async fn cross_artifact_equality_gate_citation_detail_severity_bucket_and_hedge_match() {
        let corpus_path = camerata_rules::corpus_path();
        let (corpus, errors) = camerata_rules::load_corpus_lenient(&corpus_path).await;
        assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");

        // f1: a plain grounded finding sharing SUPABASE-RLS-ENABLED-1, not hedged -> do_now.
        let f1 = finding(
            "SUPABASE-RLS-ENABLED-1",
            "supabase/migrations/1.sql",
            1,
            "critical",
        );
        // f2: the SAME rule id (same curated-findings GROUP as f1) but calibration-hedged at
        // medium severity -> routes to "held" (C5-4) while f1 stays "do_now" — proving
        // bucket is computed PER SITE, never inherited from the group's first member.
        let mut f2 = finding(
            "SUPABASE-RLS-ENABLED-1",
            "supabase/migrations/2.sql",
            5,
            "medium",
        );
        f2.confidence = Some("needs-review".to_string());
        f2.needs_review = true;

        let report = report_with(vec![f1, f2], vec!["SUPABASE-RLS-ENABLED-1"]);
        let dispositions = HashMap::new();
        let opts = empty_opts();

        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            Some(&corpus),
            &opts,
        );
        let findings_export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            Some(&corpus),
            &json,
            &HashMap::new(),
        );
        let xlsx_bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            Some(&corpus),
            &opts,
        )
        .unwrap();

        assert_eq!(
            json.curated_findings.len(),
            1,
            "both sites share one rule-id group"
        );
        let group = &json.curated_findings[0];
        assert_eq!(group.sites.len(), 2);
        assert_eq!(findings_export.findings.len(), 2);

        for site in &group.sites {
            let row = findings_export
                .findings
                .iter()
                .find(|r| r.path == site.path && r.line == site.line)
                .unwrap_or_else(|| {
                    panic!("json/inspection.json must carry a row for {}", site.path)
                });

            assert_eq!(
                row.citation_label, site.citation.label,
                "citation must be byte-identical between json/inspection.json and the PDF's curated \
                 site, for {}",
                site.path
            );
            assert_eq!(
                row.detail, site.detail,
                "detail must be byte-identical between json/inspection.json and the PDF's curated \
                 site, for {}",
                site.path
            );
            assert_eq!(
                row.severity, site.severity,
                "severity must be byte-identical between json/inspection.json and the PDF's curated \
                 site, for {}",
                site.path
            );
            assert_eq!(
                row.bucket, site.bucket,
                "bucket must be byte-identical between json/inspection.json and the PDF's curated \
                 site, for {}",
                site.path
            );
            let row_hedged = row.needs_review;
            let site_hedged = site.confidence.as_deref() == Some("needs-review");
            assert_eq!(
                row_hedged, site_hedged,
                "hedge state must be byte-identical between json/inspection.json and the PDF's curated \
                 site, for {}",
                site.path
            );

            // Now the ACTUAL xlsx bytes, not just the Rust FindingRow value — the "All
            // Findings" sheet is sheet2.xml; rows sort severity-desc so f1 (critical) is row 2
            // and f2 (medium) is row 3.
            let xlsx_row = if site.severity == "critical" { 2 } else { 3 };
            let citation_cell =
                cell_by_header(&xlsx_bytes, "All problems", "Standard cited", xlsx_row - 1);
            assert_eq!(
                citation_cell, site.citation.label,
                "xlsx Citation cell must be byte-identical to the PDF's curated-site citation"
            );
            let detail_cell =
                cell_by_header(&xlsx_bytes, "All problems", "More detail", xlsx_row - 1);
            assert_eq!(
                detail_cell, site.detail,
                "xlsx Detail cell must be byte-identical to the PDF's curated-site detail"
            );
            let needs_review_cell = cell_by_header(
                &xlsx_bytes,
                "All problems",
                "Needs a decision",
                xlsx_row - 1,
            );
            assert_eq!(
                needs_review_cell == "Yes",
                site_hedged,
                "xlsx Needs review cell must be byte-identical to the PDF's curated-site hedge \
                 state"
            );
        }

        // The group header's citation (what the template actually renders next to the FIRST
        // site) must be that site's own citation — never a different member's.
        assert_eq!(group.citation.label, group.sites[0].citation.label);

        // Real end-to-end check where the toolchain allows it: the template must compile
        // against this exact two-site, mixed-bucket, mixed-hedge data shape — proving the PDF
        // reads these same serialized fields rather than recomputing anything of its own.
        if typst_available() {
            let pdf = crate::report_export::compile_pdf(&json)
                .await
                .expect("compile_pdf must succeed for a mixed-bucket, mixed-hedge group");
            assert!(pdf.starts_with(b"%PDF"));
        } else {
            eprintln!(
                "skipping the compile_pdf leg of cross_artifact_equality_gate_...: typst not on \
                 PATH"
            );
        }
    }

    // ── C4-P4 residual defect 2: no raw rule id in client-facing "also matches" prose ──────

    /// `json/inspection.json`'s `also_matches` field (and the xlsx "Also matches" column it mirrors
    /// verbatim) used to be `f.also_matches.join(", ")` — the raw internal rule ids, exactly
    /// the kind of token a client has no way to decode. Both must now render the OTHER rule's
    /// human-readable TITLE instead, never the bare id.
    #[tokio::test]
    async fn also_matches_column_and_findings_json_render_titles_never_raw_rule_ids() {
        let corpus_path = camerata_rules::corpus_path();
        let (corpus, errors) = camerata_rules::load_corpus_lenient(&corpus_path).await;
        assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");

        let other_rule_id = "SEC-NO-HARDCODED-SECRETS-1";
        let other_title = corpus
            .get_by_id(other_rule_id)
            .expect("fixture assumes this rule exists in the real corpus")
            .title
            .clone();

        let mut f = finding("SUPABASE-RLS-ENABLED-1", "a.sql", 1, "critical");
        f.also_matches = vec![other_rule_id.to_string()];

        let report = report_with(vec![f], vec![]);
        let dispositions = HashMap::new();
        let opts = empty_opts();
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            Some(&corpus),
            &opts,
        );
        let findings_export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            Some(&corpus),
            &json,
            &HashMap::new(),
        );

        assert_eq!(findings_export.findings.len(), 1);
        let row = &findings_export.findings[0];
        assert!(
            row.also_matches.contains(&other_title),
            "json/inspection.json also_matches must render the rule TITLE, got: {:?}",
            row.also_matches
        );
        assert!(
            !row.also_matches.contains(other_rule_id),
            "json/inspection.json also_matches must never contain the raw rule id, got: {:?}",
            row.also_matches
        );

        let xlsx_bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            Some(&corpus),
            &opts,
        )
        .unwrap();
        // The Rules cell is the rule's own title, then the other rules that flagged the place.
        let rules_cell = cell_by_header(&xlsx_bytes, "All problems", "Rules", 1);
        let also_matches_cell = rules_cell
            .split_once('\n')
            .map(|(_, rest)| rest.to_string())
            .unwrap_or_default();
        assert_eq!(
            also_matches_cell, row.also_matches,
            "the xlsx Also matches column must be byte-identical to json/inspection.json"
        );
        assert!(
            !also_matches_cell.contains(other_rule_id),
            "the xlsx Also matches column must never contain the raw rule id, got: {also_matches_cell:?}"
        );

        // Also exercise the PDF's own curated-site field directly: the group header is on the
        // FIRST (and only) site here.
        assert_eq!(json.curated_findings.len(), 1);
        let site = &json.curated_findings[0].sites[0];
        assert!(site.also_matches_titles.contains(&other_title));
        assert!(!site.also_matches_titles.iter().any(|t| t == other_rule_id));
    }

    /// An `also_matches` id with no resolvable corpus title must be DROPPED, never fall back to
    /// the bare id (that fallback is fine for a finding's own PRIMARY title — see
    /// `title_for_finding` — but would reintroduce the raw-id leak here).
    #[test]
    fn also_matches_with_no_corpus_entry_is_dropped_not_shown_as_a_raw_id() {
        let mut f = finding("SUPABASE-RLS-ENABLED-1", "a.sql", 1, "critical");
        f.also_matches = vec!["SOME-UNKNOWN-RULE-ID-1".to_string()];
        let titles = crate::report_export::also_matches_titles(&f.also_matches, None);
        assert!(
            titles.is_empty(),
            "an unresolvable also_matches id must be dropped, not shown raw: {titles:?}"
        );
    }

    /// req_c5: a merged row's absorbed evidence sites (`Finding::also_locations`) reach
    /// `json/inspection.json` verbatim, together with an explicit `site_count` — before W7 neither
    /// field was exported anywhere, so a row representing three detected sites was
    /// observationally identical to a single-site row (tracker C5: an over-merge was
    /// indistinguishable from a detection miss in every client artifact).
    #[test]
    fn req_c5_absorbed_sites_are_observable_in_findings_json() {
        let mut f = finding("SEC-NO-RAW-SQL-CONCAT-1", "src/orders.rs", 10, "high");
        f.also_locations = vec![
            crate::onboard::MergedLocation::site(
                "owner/repo".to_string(),
                "src/orders.rs".to_string(),
                24,
                "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
                "let q = format!(\"SELECT ... {}\", id);".to_string(),
                false,
            ),
            crate::onboard::MergedLocation::site(
                "owner/repo".to_string(),
                "src/orders.rs".to_string(),
                41,
                "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
                "let q = \"DELETE ...\".to_string() + &id;".to_string(),
                true,
            ),
        ];
        let report = report_with(vec![f], vec!["SEC-NO-RAW-SQL-CONCAT-1"]);
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        );
        let export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &json,
            &HashMap::new(),
        );
        let row = serde_json::to_value(&export.findings[0]).unwrap();
        assert_eq!(
            row["site_count"], 3,
            "one own site + two absorbed sites must read as 3, got: {row}"
        );
        let locs = row["also_locations"]
            .as_array()
            .expect("json/inspection.json rows must carry an also_locations array");
        assert_eq!(locs.len(), 2);
        assert_eq!(locs[0]["path"], "src/orders.rs");
        assert_eq!(locs[0]["line"], 24);
        assert_eq!(locs[1]["line"], 41);
        assert_eq!(locs[1]["consequence"], true);

        // The workbook renders the same sites in the "Also found at" column (path:line,
        // client-facing — no raw rule ids), with the consequence site labeled.
        let xlsx = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        let shared = read_zip_entry(&xlsx, "xl/sharedStrings.xml");
        assert!(
            shared.contains("src/orders.rs:24"),
            "the workbook must name the absorbed site src/orders.rs:24"
        );
        assert!(
            shared.contains("src/orders.rs:41 (also affected)"),
            "the workbook must label the consequence site"
        );

        // And the PDF's own data (the report JSON) carries the same multiplicity on the
        // curated site, so no artifact under-reports the site count relative to another.
        let site = &json.curated_findings[0].sites[0];
        assert_eq!(site.site_count, 3);
        assert_eq!(site.also_locations.len(), 2);
    }

    /// Amendment A1: a source collapsed into a row keeps its OWN line. json/inspection.json carries it in
    /// `flagged_by` with its path and line, `site_count` counts it as a place, and the workbook's
    /// "Also found at" column names it. (The SARIF half of the same test lands with the SARIF
    /// work order.)
    #[test]
    fn collapsed_sources_keep_their_own_line_in_sites_sheet_and_sarif() {
        let mut floor = finding("SEC-NO-RAW-SQL-CONCAT-1", "src/orders.rs", 10, "high");
        floor.snippet = "let q = format!(\"SELECT {}\", id);".to_string();
        let mut tool = finding(
            "camerata.security.sql-string-concat-python",
            "src/orders.rs",
            12,
            "high",
        );
        tool.snippet = "let q = format!(\"SELECT {}\", id);".to_string();
        tool.preview = true;
        tool.preview_tool = Some("semgrep".to_string());
        let collapsed = crate::review_tree::collapse_identical(
            vec![floor, tool],
            &crate::review_tree::ToolMap::builtin(),
        );
        assert_eq!(collapsed.rows.len(), 1);
        let report = report_with(collapsed.rows, vec!["SEC-NO-RAW-SQL-CONCAT-1"]);
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        );
        let export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &json,
            &HashMap::new(),
        );
        let row = serde_json::to_value(&export.findings[0]).unwrap();
        let sources = row["flagged_by"]
            .as_array()
            .expect("flagged_by is exported");
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0]["path"], "src/orders.rs");
        assert_eq!(sources[0]["line"], 12, "the source keeps its own line");
        assert_eq!(sources[0]["tool"], "semgrep");
        assert_eq!(
            sources[0]["site_id"],
            crate::report_export::site_id(&report.findings[0].flagged_by[0].site_key),
            "the source is named as a row is"
        );
        assert!(
            sources[0].get("site_key").is_none(),
            "a key is never printed: {row}"
        );
        assert_eq!(
            row["site_count"], 2,
            "the source's line is another place: {row}"
        );
        let xlsx = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        let shared = read_zip_entry(&xlsx, "xl/sharedStrings.xml");
        assert!(
            shared.contains("src/orders.rs:12"),
            "the workbook names the collapsed source's own line"
        );
    }

    /// #586 check 1: a finding the collapse folded into a row of another rule is still listed in
    /// the workbook and in the data the PDF is drawn from, under its OWN rule id and location.
    #[test]
    fn a_row_merged_into_another_rule_is_listed_with_its_own_rule_and_location() {
        let mut floor = finding("SEC-NO-RAW-SQL-CONCAT-1", "src/orders.rs", 10, "high");
        floor.snippet = "let q = format!(\"SELECT {}\", id);".to_string();
        let merged_rule = "camerata.security.sql-string-concat-python";
        let mut tool = finding(merged_rule, "src/orders.rs", 12, "high");
        tool.snippet = floor.snippet.clone();
        tool.preview = true;
        tool.preview_tool = Some("semgrep".to_string());
        let collapsed = crate::review_tree::collapse_identical(
            vec![floor, tool],
            &crate::review_tree::ToolMap::builtin(),
        );
        assert_eq!(collapsed.rows.len(), 1);
        assert_ne!(
            collapsed.rows[0].rule_id, merged_rule,
            "the survivor is the other rule"
        );
        let report = report_with(collapsed.rows, vec!["SEC-NO-RAW-SQL-CONCAT-1"]);
        let reviewed = crate::report_export::ReviewedReport::unreviewed(
            &report.clone().seal(),
            &HashMap::new(),
        );
        let json = crate::report_export::build_report_json(&reviewed, None, &empty_opts());
        let wire = serde_json::to_string(&json).unwrap();
        assert!(
            wire.contains(merged_rule),
            "the PDF data names the merged rule: {wire}"
        );
        assert!(wire.contains("src/orders.rs"), "and its location");
        let export = build_findings_export(&reviewed, None, &json, &HashMap::new());
        let row = serde_json::to_value(&export.findings[0]).unwrap();
        assert_eq!(row["flagged_by"][0]["rule_id"], merged_rule);
        assert_eq!(row["flagged_by"][0]["line"], 12);
        let xlsx = build_workbook(&reviewed, None, &empty_opts()).unwrap();
        let shared = read_zip_entry(&xlsx, "xl/sharedStrings.xml");
        assert!(
            shared.contains(merged_rule),
            "the workbook names the merged rule"
        );
        assert!(shared.contains("src/orders.rs:12"), "and its own line");
    }

    /// req_c6: a rule that FIRED and was merged away as a group member must never render
    /// "0 / clean" on the Coverage sheet. Before W7, `build_coverage_rows` counted PRIMARY
    /// rows only, so a rule whose every row was absorbed into another rule's primary (its id
    /// demoted to `also_matches`, its site preserved in `also_locations`) read as green,
    /// zero-findings coverage — a rule that found something and lost it rendered exactly
    /// like a rule that found nothing.
    #[test]
    fn req_c6_a_rule_merged_away_as_a_member_never_renders_clean_on_the_coverage_sheet() {
        let mut primary = finding("SEC-NO-RAW-SQL-CONCAT-1", "src/orders.rs", 10, "high");
        primary.also_matches = vec!["SEC-NO-HARDCODED-SECRETS-1".to_string()];
        primary.also_locations = vec![crate::onboard::MergedLocation::site(
            "owner/repo".to_string(),
            "src/orders.rs".to_string(),
            12,
            "SEC-NO-HARDCODED-SECRETS-1".to_string(),
            "let key = \"sk_live_...\";".to_string(),
            false,
        )];
        let report = report_with(
            vec![primary],
            vec!["SEC-NO-RAW-SQL-CONCAT-1", "SEC-NO-HARDCODED-SECRETS-1"],
        );
        let (rows, _deps) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &HashMap::new(),
        );
        let coverage = build_coverage_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            &rows,
            None,
        );
        let absorbed_rule = coverage
            .iter()
            .find(|c| c.rule_id == "SEC-NO-HARDCODED-SECRETS-1")
            .expect("the absorbed rule must still have a coverage row");
        assert!(
            absorbed_rule.findings_count > 0,
            "a rule that fired and was absorbed by a merge must never read 0/clean — the C6 \
             shape: {}",
            absorbed_rule.findings_count
        );
        // The surviving primary's own count covers its own site plus its absorbed same-rule
        // sites (none here), unchanged.
        let primary_rule = coverage
            .iter()
            .find(|c| c.rule_id == "SEC-NO-RAW-SQL-CONCAT-1")
            .unwrap();
        assert_eq!(primary_rule.findings_count, 1);
    }

    /// req_c6: a same-location demotion (an `also_matches` entry with NO site record of its
    /// own) still counts — the weaker of the two absorption shapes must also never render
    /// clean.
    #[test]
    fn req_c6_a_same_location_demotion_also_never_renders_clean() {
        let mut primary = finding("SEC-NO-RAW-SQL-CONCAT-1", "src/orders.rs", 10, "high");
        primary.also_matches = vec!["ARCH-NO-DIRECT-DB-1".to_string()];
        let report = report_with(
            vec![primary],
            vec!["SEC-NO-RAW-SQL-CONCAT-1", "ARCH-NO-DIRECT-DB-1"],
        );
        let (rows, _deps) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &HashMap::new(),
        );
        let coverage = build_coverage_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            &rows,
            None,
        );
        let demoted = coverage
            .iter()
            .find(|c| c.rule_id == "ARCH-NO-DIRECT-DB-1")
            .unwrap();
        assert!(
            demoted.findings_count > 0,
            "a same-location demotion must still count as the rule having fired"
        );
    }

    /// req_g1/req_g2 (W7): the workbook's Coverage sheet discloses non-dependency tool
    /// coverage gaps (one concise client-facing line per tool — G3) and names every rule the
    /// ledger confirms did not run. Before W7 the workbook carried neither: only osv-scanner
    /// notes reached it (Dependencies sheet), and ledger-excluded rules reached the report
    /// JSON only.
    #[test]
    fn req_g1_g2_coverage_sheet_discloses_tool_gaps_and_rules_not_run() {
        let f = finding("SEC-NO-RAW-SQL-CONCAT-1", "src/a.rs", 3, "high");
        let mut report = report_with(vec![f], vec!["SEC-NO-RAW-SQL-CONCAT-1"]);
        report.coverage_notes = vec![crate::onboard::CoverageNote {
            tool_failed: false,
            repo: None,
            tool: "eslint".to_string(),
            message: "Could not preview 12 rule(s) with eslint: spawn ENOENT.".to_string(),
        }];
        report.ledger.record_rule(
            "",
            "JS-SOME-NEVER-RUN-RULE-1",
            crate::scan_ledger::RuleTier::ExternalTool,
            false,
            Some("preview tool failed to start".to_string()),
            0,
            0,
        );
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        let shared = read_zip_entry(&bytes, "xl/sharedStrings.xml");
        assert!(
            shared.contains("Tool did not run"),
            "Not checked must carry the tool-coverage rows"
        );
        assert!(
            shared
                .contains("The eslint static-analysis checks did not fully run in this inspection"),
            "the disclosure must name the tool in client language"
        );
        assert!(
            !shared.contains("ENOENT"),
            "the raw internal diagnostic must not reach the workbook (G3)"
        );
        assert!(
            shared.contains("Rule not run") && shared.contains("JS-SOME-NEVER-RUN-RULE-1"),
            "a ledger-excluded rule must be named on the Not checked sheet"
        );
    }

    /// The workbook's preview-tool line follows the ledger like the PDF's: a selected rule no
    /// preview tool is wired for is judged by the model and the ledger records it as run, so the
    /// Coverage sheet must not say it is missing; a rule the ledger does not show as run keeps it.
    #[test]
    fn the_coverage_sheet_says_no_preview_tool_only_when_the_ledger_shows_the_rule_not_run() {
        let workbook_text = |ran: bool| {
            let f = finding("SEC-NO-RAW-SQL-CONCAT-1", "src/a.rs", 3, "high");
            let mut report = report_with(vec![f], vec!["SEC-NO-RAW-SQL-CONCAT-1"]);
            report.coverage_notes = vec![crate::scan_tools::unrouted_note("JS-NO-TOOL-RULE-1")];
            if ran {
                report.ledger.record_rule(
                    "owner/repo",
                    "JS-NO-TOOL-RULE-1",
                    crate::scan_ledger::RuleTier::Semantic,
                    true,
                    None,
                    4,
                    0,
                );
            }
            let bytes = build_workbook(
                &crate::report_export::ReviewedReport::unreviewed(
                    &report.clone().seal(),
                    &HashMap::new(),
                ),
                None,
                &empty_opts(),
            )
            .unwrap();
            read_zip_entry(&bytes, "xl/sharedStrings.xml")
        };
        assert!(
            !workbook_text(true).contains("were not checked in this inspection"),
            "the ledger shows the rule ran"
        );
        assert!(
            workbook_text(false).contains("were not checked in this inspection"),
            "the ledger does not show the rule as run"
        );
    }

    /// A member absorbed at the row's own line is the same place: the workbook counts one site
    /// and prints the "Also flagged here" note (with the member's headline and severity).
    #[test]
    fn a_same_line_member_is_a_note_not_another_site_in_the_workbook() {
        let mut f = finding("SEC-NO-RAW-SQL-CONCAT-1", "src/orders.rs", 10, "medium");
        f.also_locations = vec![crate::onboard::MergedLocation::site(
            "owner/repo",
            "src/orders.rs",
            10,
            "AI-INVENTED-1",
            "x",
            false,
        )
        .with_rating("critical", "Any user can read any invoice")];
        let report = report_with(vec![f], vec!["SEC-NO-RAW-SQL-CONCAT-1"]);
        let sealed = report.seal();
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            None,
            &empty_opts(),
        );
        let export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            None,
            &json,
            &HashMap::new(),
        );
        let row = serde_json::to_value(&export.findings[0]).unwrap();
        assert_eq!(row["site_count"], 1, "{row}");
        let xlsx = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            None,
            &empty_opts(),
        )
        .unwrap();
        let shared = read_zip_entry(&xlsx, "xl/sharedStrings.xml");
        assert!(
            shared.contains("Also flagged here as Any user can read any invoice (critical)"),
            "the note is in the workbook"
        );
    }

    /// A line-0 row with a snippet longer than the workbook cap and an absorbed member quoting
    /// the same raw snippet are the same place; the workbook cap must not tell them apart.
    #[test]
    fn a_long_snippet_row_and_its_same_place_member_are_one_site_in_the_workbook() {
        let long = "x".repeat(WORKBOOK_SNIPPET_MAX_CHARS + 500);
        let mut f = finding("SEC-NO-RAW-SQL-CONCAT-1", "src/orders.rs", 0, "medium");
        f.snippet = long.clone();
        f.also_locations = vec![crate::onboard::MergedLocation::site(
            f.repo.clone(),
            "src/orders.rs",
            0,
            "AI-INVENTED-1",
            long,
            false,
        )
        .with_rating("critical", "Second view of the same place")];
        let report = report_with(vec![f], vec!["SEC-NO-RAW-SQL-CONCAT-1"]);
        let sealed = report.seal();
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            None,
            &empty_opts(),
        );
        let export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            None,
            &json,
            &HashMap::new(),
        );
        let row = serde_json::to_value(&export.findings[0]).unwrap();
        assert_eq!(row["site_count"], 1, "{row}");
        let xlsx = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            None,
            &empty_opts(),
        )
        .unwrap();
        let shared = read_zip_entry(&xlsx, "xl/sharedStrings.xml");
        assert!(
            shared.contains("Also flagged here as Second view of the same place (critical)"),
            "the same-place member is a note, not a second site"
        );
    }

    /// req_c5: an un-merged row reads `site_count == 1` with an empty `also_locations` —
    /// the C5 export must never inflate a single-site row into a multi-site claim.
    #[test]
    fn req_c5_unmerged_row_site_count_is_exactly_one() {
        let f = finding("SEC-NO-RAW-SQL-CONCAT-1", "src/orders.rs", 10, "high");
        let report = report_with(vec![f], vec!["SEC-NO-RAW-SQL-CONCAT-1"]);
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        );
        let export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &json,
            &HashMap::new(),
        );
        let row = serde_json::to_value(&export.findings[0]).unwrap();
        assert_eq!(row["site_count"], 1);
        assert_eq!(row["also_locations"].as_array().unwrap().len(), 0);
    }

    // ── Pass 3 (CLIENT DELIVERABLES): the workbook is partitioned by KIND ─────────────────
    //
    // Zach: "Excel = the meat and potatoes. Needs rethinking: separate worksheets for
    // findings, conventions, deviations, coverage. This is where the specifics live."
    //
    // Every test below asserts on the WORKBOOK BYTES, per sheet, not on a Rust row vector —
    // a sheet writer that early-returns, or a row routed to no sheet at all, must fail here
    // and not in a client's hands.

    /// The second place of a departure from URI-versioned endpoints.
    fn also_departs() -> crate::onboard::MergedLocation {
        let (repo, path) = ("owner/repo", "src/api/teams.rs");
        crate::onboard::MergedLocation::site(repo, path, 9, "ARCH-API-VERSIONING-1", "x", false)
    }

    /// A fixture carrying ALL FIVE kinds plus a legacy (kind-less) row — the only shape that
    /// can exercise the partition. Headlines are distinct per rule so a per-row presence
    /// check is meaningful.
    fn all_five_kinds() -> Vec<Finding> {
        use camerata_api_types::audit::{
            ConventionObservedKind, DeviationKind, FindingKind, NoConventionKind, NotAssessedKind,
            NotAssessedReason, ObservedOptionUsage,
        };
        // Two places: the number of departures is counted from the rows (#1772).
        let mut departs = finding("ARCH-API-VERSIONING-1", "src/api/users.rs", 4, "medium");
        departs.also_locations.push(also_departs());
        vec![
            kinded(
                finding("SEC-INJECTION-1", "src/orders.rs", 10, "critical"),
                FindingKind::Defect,
            ),
            kinded(
                departs,
                FindingKind::Deviation(DeviationKind {
                    deviating_sites: 2,
                    assessed_sites: Some(47),
                    convention_option_id: Some("versioned".to_string()),
                    convention_label: "URI-versioned endpoints".to_string(),
                    standard_source: None,
                    differs_from_default: None,
                    following_sites: None,
                }),
            ),
            kinded(
                finding("ARCH-PAGINATION-1", "src/api/list.rs", 7, "info"),
                FindingKind::ConventionObserved(ConventionObservedKind {
                    convention_option_id: "cursor".to_string(),
                    convention_label: "Cursor pagination".to_string(),
                    standard_source: None,
                    differs_from_default: None,
                    other_places: 0,
                    open_places: 0,
                    checked_places: None,
                }),
            ),
            kinded(
                finding("ARCH-ERROR-SHAPE-1", "src/api/errors.rs", 1, "info"),
                FindingKind::NoConvention(NoConventionKind {
                    observed_options: vec![
                        ObservedOptionUsage {
                            option_id: "rfc7807".to_string(),
                            label: "RFC 7807 problem+json".to_string(),
                            sites: Some(3),
                        },
                        ObservedOptionUsage {
                            option_id: "ad-hoc".to_string(),
                            label: "Ad-hoc error bodies".to_string(),
                            sites: Some(1),
                        },
                    ],
                    left_to_client: false,
                }),
            ),
            kinded(
                finding("JS-NO-EVAL-1", "src/legacy.js", 2, "info"),
                FindingKind::NotAssessed(NotAssessedKind {
                    reason: NotAssessedReason::ToolFailed,
                    reason_detail: "eslint exited 2: spawn ENOENT in the scanned repo".to_string(),
                }),
            ),
            // Producer predates the taxonomy / was missed by the backfill.
            finding("LEGACY-UNMAPPED-1", "src/old.rs", 9, "high"),
        ]
    }

    /// req_pass3: EVERY row `json/inspection.json` exports lands on exactly ONE of the three kind
    /// destinations — All Findings, Conventions, or Coverage's "could not complete" section.
    ///
    /// The restructure's entire risk lives here. Before Pass 3 every non-FP row went to one
    /// sheet, so conservation was trivially true; routing five kinds to three destinations
    /// makes both "lands nowhere" and "lands twice" reachable, and either is a PARITY FAULT
    /// by name (the grader's own verdict, and the exact blindness behind the hearth 0/12
    /// result) rather than a cosmetic slip. Keyed on each row's HEADLINE, which is row-specific
    /// prose — the same identity the self-measurement parity harness uses.
    ///
    /// FAILS BEFORE THE CHANGE: there was no Conventions sheet and no Coverage not-assessed
    /// section, so `sheet_entry_for("Conventions")` had no sheet to resolve. Re-verified
    /// against the flattened behaviour by routing every kind to `KindSheet::Findings`: the
    /// convention/not-assessed rows then land on All Findings as well, and the "exactly one
    /// destination" count reads 1 for rows that should be on Conventions — caught as
    /// `found on 0 of the three` for the Conventions rows under the empty-sheet note.
    #[test]
    fn req_pass3_every_exported_row_lands_on_exactly_one_sheet() {
        let mut rows = all_five_kinds();
        let fp = finding("SEC-FP-1", "src/fixture.rs", 3, "high");
        let mut dispositions = HashMap::new();
        dispositions.insert(finding_key(&fp), wire("FalsePositive", "test fixture code"));
        rows.push(fp);

        let report = report_with(rows, vec![]);
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            None,
            &empty_opts(),
        );
        let export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            None,
            &json,
            &HashMap::new(),
        );
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &dispositions,
            ),
            None,
            &empty_opts(),
        )
        .unwrap();

        let headlines: Vec<String> = export.findings.iter().map(|r| r.headline.clone()).collect();
        assert_eq!(
            headlines.len(),
            6,
            "the FP is excluded; all six kinded rows must still export"
        );
        let distinct: HashSet<&String> = headlines.iter().collect();
        assert_eq!(
            distinct.len(),
            headlines.len(),
            "the fixture's headlines must be distinct or a per-row presence check is vacuous: \
             {headlines:#?}"
        );

        let destinations = ["All problems", "Your conventions", "Not checked"];
        let cells: Vec<Vec<String>> = destinations
            .iter()
            .map(|s| sheet_cell_strings(&bytes, s))
            .collect();
        for headline in &headlines {
            let hits: Vec<&str> = destinations
                .iter()
                .zip(cells.iter())
                .filter(|(_, c)| c.iter().any(|s| s == headline))
                .map(|(name, _)| *name)
                .collect();
            assert_eq!(
                hits.len(),
                1,
                "row {headline:?} must appear on EXACTLY ONE of {destinations:?}, found on \
                 {hits:?}. Zero means the row reached no artifact surface (a parity fault); \
                 two means the kind partition double-counts it."
            );
        }

        // And the partition's arithmetic, independently: the two row-shaped sheets plus the
        // not-assessed section must account for every exported row, with nothing left over.
        let findings_sheet = sheet_data_row_count(&bytes, "All problems");
        let conventions_sheet = sheet_data_row_count(&bytes, "Your conventions");
        assert_eq!(findings_sheet, 3, "defect + deviation + unmapped");
        assert_eq!(conventions_sheet, 2, "convention observed + no convention");
        assert_eq!(
            findings_sheet + conventions_sheet + 1,
            headlines.len(),
            "the one not-assessed row is the remainder; if this drifts, a kind is being \
             dropped or duplicated"
        );
    }

    /// req_pass3: the Deviations sheet states its NUMERATOR and DENOMINATOR as numbers in
    /// their own columns, beside the convention label — so "2 of 47 sites deviate from
    /// URI-versioned endpoints" is readable off three adjacent cells with no prose parsing.
    ///
    /// FAILS BEFORE THE CHANGE: there was no Deviations sheet. The structured numbers reached
    /// `json/inspection.json` (W3) and the workbook carried neither them nor the convention label in
    /// any column — a reader had to find the two numbers inside the `Detail` sentence, which
    /// is exactly the prose-parsing the structured payload exists to abolish. Re-verified by
    /// reverting the two count columns to a single rendered sentence: `cell_number` then
    /// fails its own "this cell is a number, not a shared string" assertion.
    #[test]
    fn req_pass3_deviation_sheet_states_numerator_and_denominator() {
        let report = report_with(all_five_kinds(), vec![]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();

        assert_eq!(
            cell_by_header(&bytes, "Departures", "Convention", 1),
            "URI-versioned endpoints",
            "the convention the codebase follows is its own column, verbatim from the \
             authored corpus option"
        );
        assert_eq!(
            number_by_header(&bytes, "Departures", "Places departing", 1),
            2.0,
            "numerator: sites deviating"
        );
        assert_eq!(
            number_by_header(&bytes, "Departures", "Places checked", 1),
            47.0,
            "denominator: sites assessed"
        );

        let headers = sheet_cell_strings(&bytes, "Departures");
        for h in ["Convention", "Places departing", "Places checked"] {
            assert!(
                headers.iter().any(|s| s == h),
                "the Departures sheet must carry the {h:?} column: {headers:#?}"
            );
        }

        // One row per RULE, not per site: the payload's counts are group-level, so a per-site
        // sheet would repeat 2 and 47 down N rows and still leave the grouping implicit.
        assert_eq!(
            sheet_data_row_count(&bytes, "Departures"),
            1,
            "the fixture has one deviating rule, so the sheet has one row"
        );
    }

    /// req_pass3: a deviation whose producer could not count the denominator renders an
    /// explicit "not counted" — never 0, and never the numerator repeated.
    ///
    /// `assessed_sites: None` exists to mean "the producer could not count honestly"
    /// ([`camerata_api_types::audit::DeviationKind`]); writing 0 there would fabricate the one
    /// number it refuses to claim, and "2 of 0" is worse than no denominator at all.
    ///
    /// FAILS BEFORE THE CHANGE: no sheet rendered a denominator in any form.
    #[test]
    fn req_pass3_deviation_without_a_denominator_says_not_counted_never_zero() {
        use camerata_api_types::audit::{DeviationKind, FindingKind};
        let mut dev = kinded(
            finding("ARCH-API-VERSIONING-1", "src/api/users.rs", 4, "medium"),
            FindingKind::Deviation(DeviationKind {
                deviating_sites: 2,
                assessed_sites: None,
                convention_option_id: None,
                convention_label: "the pattern used elsewhere in this codebase".to_string(),
                standard_source: None,
                differs_from_default: None,
                following_sites: None,
            }),
        );
        dev.also_locations.push(also_departs());
        let report = report_with(vec![dev], vec![]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();

        assert_eq!(
            cell_by_header(&bytes, "Departures", "Places checked", 1),
            "not counted",
            "an uncountable denominator must say so in words"
        );
        assert_eq!(
            number_by_header(&bytes, "Departures", "Places departing", 1),
            2.0,
            "the numerator is still a real number"
        );
    }

    /// req_pass3 (the C6 discipline, extended to the new sheet): a deviation group that is ON
    /// this sheet because sites deviate can never render "0 deviating".
    ///
    /// C6 was a real shipped bug of exactly this shape — a rule that found something and lost
    /// it in a merge rendered green. The same hole exists for a producer that fills the
    /// payload's `deviating_sites` with 0 (or never fills it) while the row set plainly holds
    /// deviating sites, so the numerator is floored at the sites the workbook actually lists.
    ///
    /// FAILS BEFORE THE CHANGE: taking the payload's number verbatim renders 0, and the
    /// sheet tells a client there are no deviating sites on a row that exists because there
    /// are. Verified red by removing the `.max(locations.len())` floor in
    /// `build_deviation_groups`.
    #[test]
    fn req_pass3_deviation_group_can_never_render_zero_deviating_sites() {
        use camerata_api_types::audit::{DeviationKind, FindingKind};
        let dev = kinded(
            finding("ARCH-API-VERSIONING-1", "src/api/users.rs", 4, "medium"),
            FindingKind::Deviation(DeviationKind {
                // The producer never counted — the structural numerator is absent/zero.
                deviating_sites: 0,
                assessed_sites: Some(47),
                convention_option_id: None,
                convention_label: "URI-versioned endpoints".to_string(),
                standard_source: None,
                differs_from_default: None,
                following_sites: None,
            }),
        );
        let report = report_with(vec![dev], vec![]);
        let (rows, _dep) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &HashMap::new(),
        );
        let live: Vec<&FindingRow> = rows.iter().filter(|r| !r.is_fp).collect();
        let groups = build_deviation_groups(&live, None, None);
        assert_eq!(groups.len(), 1);
        assert_eq!(
            groups[0].deviating_sites, 1,
            "a group with one listed deviating site must never report 0"
        );

        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        assert_eq!(
            number_by_header(&bytes, "Departures", "Places departing", 1),
            1.0
        );
    }

    /// R1-3 (i): the denominator is never below the numerator. The first row of a group counted
    /// 3 assessed sites while the sheet lists 4 deviating ones, and the row read "4 of 3 sites".
    #[test]
    fn r1_3_a_deviation_group_never_shows_more_deviating_than_assessed_sites() {
        use camerata_api_types::audit::{DeviationKind, FindingKind};
        let rows: Vec<Finding> = (0..4)
            .map(|i| {
                kinded(
                    finding(
                        "ARCH-TYPED-PATH-PARAMS-1",
                        &format!("app/api/r{i}/route.ts"),
                        4,
                        "medium",
                    ),
                    FindingKind::Deviation(DeviationKind {
                        deviating_sites: 3,
                        assessed_sites: Some(3),
                        convention_option_id: None,
                        convention_label: "Typed path params".to_string(),
                        standard_source: None,
                        differs_from_default: None,
                        following_sites: None,
                    }),
                )
            })
            .collect();
        let report = report_with(rows, vec![]);
        let (rows, _dep) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &HashMap::new(),
        );
        let live: Vec<&FindingRow> = rows.iter().filter(|r| !r.is_fp).collect();
        let groups = build_deviation_groups(&live, None, None);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].deviating_sites, 4);
        assert_eq!(
            groups[0].assessed_sites,
            Some(4),
            "never fewer assessed than deviating"
        );
        // A producer that could not count stays "not counted", never invented.
        let dev = kinded(
            finding(
                "ARCH-TYPED-PATH-PARAMS-1",
                "app/api/x/route.ts",
                4,
                "medium",
            ),
            FindingKind::Deviation(DeviationKind {
                deviating_sites: 1,
                assessed_sites: None,
                convention_option_id: None,
                convention_label: "Typed path params".to_string(),
                standard_source: None,
                differs_from_default: None,
                following_sites: None,
            }),
        );
        let report = report_with(vec![dev], vec![]);
        let (rows, _dep) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &HashMap::new(),
        );
        let live: Vec<&FindingRow> = rows.iter().filter(|r| !r.is_fp).collect();
        assert_eq!(
            build_deviation_groups(&live, None, None)[0].assessed_sites,
            None
        );
    }

    /// R1-3 (ii): a group whose chosen option has no authored remediation (`parse-in-handler` in
    /// `arch-typed-path-params-1.toml`) ships the rule's default option's remediation, labelled
    /// Standard fix, instead of an empty fix and fix type.
    #[tokio::test]
    async fn r1_3_a_chosen_option_with_no_remediation_falls_back_to_the_default_options() {
        use camerata_api_types::audit::{DeviationKind, FindingKind};
        let path = camerata_rules::corpus_path();
        if !path.exists() {
            return;
        }
        let (corpus, _errs) = camerata_rules::load_corpus_lenient(&path).await;
        let rule = corpus
            .get_by_id("ARCH-TYPED-PATH-PARAMS-1")
            .expect("the rule is in the corpus");
        let default_fix = rule
            .resolved_option(None)
            .and_then(|o| o.remediation.clone())
            .expect("the default option has a remediation");
        assert!(
            rule.resolved_option(Some("parse-in-handler"))
                .is_some_and(|o| o.remediation.is_none()),
            "the premise: the chosen option has none"
        );
        let mut f = kinded(
            finding(
                "ARCH-TYPED-PATH-PARAMS-1",
                "app/api/x/route.ts",
                4,
                "medium",
            ),
            FindingKind::Deviation(DeviationKind {
                deviating_sites: 1,
                assessed_sites: Some(3),
                convention_option_id: Some("typed-extraction".to_string()),
                convention_label: "Typed path params".to_string(),
                standard_source: None,
                differs_from_default: None,
                following_sites: None,
            }),
        );
        f.evaluated_option_id = Some("parse-in-handler".to_string());
        // The strict resolver (defect rows) still omits; only the deviation resolver falls back.
        assert_eq!(
            crate::report_export::resolve_fix("ARCH-TYPED-PATH-PARAMS-1", Some(&corpus), &f, None),
            None
        );
        let report = report_with(vec![f], vec![]);
        let (rows, _dep) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &HashMap::new(),
        );
        let live: Vec<&FindingRow> = rows.iter().filter(|r| !r.is_fp).collect();
        let groups = build_deviation_groups(&live, None, Some(&corpus));
        assert_eq!(groups.len(), 1);
        assert!(
            !groups[0].recommended_fix.is_empty(),
            "the fix must not be empty"
        );
        assert_eq!(groups[0].fix_type, "Standard fix");
        let first_words: String = default_fix
            .split_whitespace()
            .take(4)
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            groups[0].recommended_fix.contains(&first_words),
            "{:?} vs {first_words:?}",
            groups[0].recommended_fix
        );
    }

    /// Review of R1-3 (ii): one deviation row, one fix, in every artifact. The workbook's group
    /// fix, `json/inspection.json`'s `fix` and the PDF data's curated site fix are the same Standard fix
    /// (the default option's remediation) for the ARCH-TYPED-PATH-PARAMS-1 / parse-in-handler
    /// deviation, and a defect row stays strict in all of them.
    #[tokio::test]
    async fn r1_3_a_deviation_row_has_the_same_fix_in_every_artifact() {
        use camerata_api_types::audit::{DeviationKind, FindingKind};
        let path = camerata_rules::corpus_path();
        if !path.exists() {
            return;
        }
        let (corpus, _errs) = camerata_rules::load_corpus_lenient(&path).await;
        let mut f = kinded(
            finding(
                "ARCH-TYPED-PATH-PARAMS-1",
                "app/api/x/route.ts",
                4,
                "medium",
            ),
            FindingKind::Deviation(DeviationKind {
                deviating_sites: 1,
                assessed_sites: Some(3),
                convention_option_id: Some("typed-extraction".to_string()),
                convention_label: "Typed path params".to_string(),
                standard_source: None,
                differs_from_default: None,
                following_sites: None,
            }),
        );
        f.evaluated_option_id = Some("parse-in-handler".to_string());
        let report = report_with(vec![f], vec!["ARCH-TYPED-PATH-PARAMS-1"]);
        let sealed = report.clone().seal();

        let (rows, _dep) = partition_rows(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &HashMap::new(),
        );
        let live: Vec<&FindingRow> = rows.iter().filter(|r| !r.is_fp).collect();
        let workbook_fix = build_deviation_groups(&live, None, Some(&corpus))[0]
            .recommended_fix
            .clone();
        assert!(!workbook_fix.is_empty());

        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            Some(&corpus),
            &empty_opts(),
        );
        let export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            Some(&corpus),
            &json,
            &HashMap::new(),
        );
        let findings_json_fix = export.findings[0].fix.clone().unwrap_or_default();
        assert_eq!(findings_json_fix, workbook_fix, "json/inspection.json fix");

        let pdf_fix = json
            .curated_findings
            .iter()
            .flat_map(|g| g.sites.iter())
            .find(|s| s.path == "app/api/x/route.ts")
            .expect("the deviation site is in the curated data")
            .fix
            .clone()
            .unwrap_or_default();
        assert_eq!(
            crate::report_export::fix_text::plain(&pdf_fix),
            workbook_fix,
            "PDF curated site fix"
        );
    }

    /// R1-5: in a multi-repo export the not-assessed rows say which service each is about, in the
    /// same `repo` column `deviations` and `conventions` carry (the CSV and the JSON, and a
    /// Service column in the workbook's Coverage section). A single-repo export keeps its shape.
    #[test]
    fn r1_5_not_assessed_rows_name_their_repo_in_a_multi_repo_export() {
        use camerata_api_types::audit::{FindingKind, NotAssessedKind, NotAssessedReason};
        let not_assessed = |repo: &str, reason| {
            let mut f = kinded(
                finding("RUST-NO-UNWRAP-1", "", 0, "info"),
                FindingKind::NotAssessed(NotAssessedKind {
                    reason,
                    reason_detail: "internal diagnostic".to_string(),
                }),
            );
            f.repo = repo.to_string();
            f
        };
        let mut report = report_with(
            vec![
                not_assessed("owner/api", NotAssessedReason::PassFailed),
                not_assessed("owner/web", NotAssessedReason::NoFilesMatched),
            ],
            vec![],
        );
        report.repos = vec!["owner/api".to_string(), "owner/web".to_string()];
        let sealed = report.clone().seal();

        let csv_of = |sealed: &crate::onboard::SealedReport| -> Vec<(String, Vec<u8>)> {
            build_csv_exports(
                &crate::report_export::ReviewedReport::unreviewed(sealed, &HashMap::new()),
                None,
                &empty_opts(),
            )
            .unwrap()
        };
        let exports = csv_of(&sealed);
        let bytes = &exports
            .iter()
            .find(|(n, _)| n == "csv/not-assessed.csv")
            .unwrap()
            .1;
        let mut rdr = csv::Reader::from_reader(bytes.as_slice());
        let headers = rdr.headers().unwrap().clone();
        let repo_col = headers
            .iter()
            .position(|h| h == "repo")
            .expect("a multi-repo not-assessed.csv carries the repo column");
        let mut repos: Vec<String> = rdr
            .records()
            .map(|r| r.unwrap()[repo_col].to_string())
            .collect();
        repos.sort();
        assert_eq!(repos, vec!["owner/api", "owner/web"]);

        let json = build_json_exports(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            None,
            &empty_opts(),
        )
        .unwrap();
        let rows: serde_json::Value = serde_json::from_slice(
            &json
                .iter()
                .find(|(n, _)| n == "json/not-assessed.json")
                .unwrap()
                .1,
        )
        .unwrap();
        let mut json_repos: Vec<&str> = rows
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["repo"].as_str().unwrap())
            .collect();
        json_repos.sort();
        assert_eq!(json_repos, vec!["owner/api", "owner/web"]);

        // The workbook still builds, with the Service column in the Coverage section.
        let book = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
            None,
            &empty_opts(),
        )
        .unwrap();
        assert_eq!(&book[0..2], b"PK");

        // A single-repo export is unchanged: no repo column, still valid.
        let single = report_with(
            vec![not_assessed("owner/repo", NotAssessedReason::PassFailed)],
            vec![],
        )
        .seal();
        let exports = csv_of(&single);
        let bytes = &exports
            .iter()
            .find(|(n, _)| n == "csv/not-assessed.csv")
            .unwrap()
            .1;
        let mut rdr = csv::Reader::from_reader(bytes.as_slice());
        assert!(!rdr.headers().unwrap().iter().any(|h| h == "repo"));
        assert_eq!(rdr.records().count(), 1);
    }

    /// req_pass3: the Conventions sheet reports the two convention statements DISTINCTLY and
    /// in client language — "followed consistently" with the convention named, and "no single
    /// convention adopted" with the patterns actually in use and their site counts — and
    /// neither statement appears among the findings.
    ///
    /// This sheet is a shipped feature, not filler (A5.5): the audit derives the client's
    /// conventions and these become their `AGENTS.md`. A client must be able to read it and
    /// see what their codebase already does well and consistently.
    ///
    /// FAILS BEFORE THE CHANGE: these rows sat on the one findings sheet, interleaved by
    /// severity with real defects, with the raw wire tag `convention_observed` in a `Kind`
    /// cell as the only indication of what they were, and the convention label reachable
    /// nowhere in the workbook at all (it lived only in `json/inspection.json`'s payload).
    #[test]
    fn req_pass3_conventions_sheet_reports_followed_and_no_convention_distinctly() {
        let report = report_with(all_five_kinds(), vec![]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();

        let conventions = sheet_cell_strings(&bytes, "Your conventions");
        let has = |needle: &str| conventions.iter().any(|s| s == needle);
        assert!(
            has("Followed consistently, no exceptions found"),
            "the zero-violation statement must read as plain language: {conventions:#?}"
        );
        assert!(
            has("Cursor pagination"),
            "the convention the codebase follows must be named: {conventions:#?}"
        );
        assert!(
            has("No single convention adopted"),
            "the no-convention statement must be distinct from the followed one"
        );
        // The observed split is ONE cell (one line per option), so this is a containment
        // check on that cell rather than a whole-cell equality like the others.
        assert!(
            conventions
                .iter()
                .any(|s| s.contains("RFC 7807 problem+json (3 places)")
                    && s.contains("Ad-hoc error bodies (1 place)")),
            "the observed split must be enumerated with per-option site counts, one option \
             per line in the 'Patterns in use' cell: {conventions:#?}"
        );
        assert!(
            !conventions
                .iter()
                .any(|s| s.contains("convention_observed") || s.contains("no_convention")),
            "no raw wire tag may reach a client-facing cell: {conventions:#?}"
        );

        // And they are NOT among the findings: a client scanning "what is wrong" must not
        // read "you consistently use cursor pagination" in the same list as an injection.
        let findings = sheet_cell_strings(&bytes, "All problems");
        assert!(
            !findings.iter().any(|s| s == "Cursor pagination"),
            "a convention observation must not render on the findings sheet"
        );
    }

    /// req_pass3: a `NotAssessed` row renders on COVERAGE, with its reason in client
    /// language — and never among the findings, and never carrying the producer's own
    /// diagnostic.
    ///
    /// "Armed but not evaluable" is honesty about coverage, not an accusation: giving it equal
    /// billing with a defect both overstates it and buries the defects. It is still an
    /// exported row, so the section renders the row's own headline verbatim, which is what
    /// keeps artifact parity true across the partition.
    ///
    /// G3 is the other half: the payload's `reason_detail` is the producer's verbatim
    /// diagnostic ("eslint exited 2: spawn ENOENT…") and must not reach the client — the same
    /// discipline W7 applied to the tool-coverage disclosures.
    ///
    /// FAILS BEFORE THE CHANGE: the row sat on the findings sheet with the tag
    /// `not_assessed`, and the Coverage sheet had no section for it.
    #[test]
    fn req_pass3_not_assessed_renders_on_coverage_not_among_the_findings() {
        let report = report_with(all_five_kinds(), vec![]);
        let json = crate::report_export::build_report_json(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        );
        let export = build_findings_export(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &json,
            &HashMap::new(),
        );
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();

        let na_headline = export
            .findings
            .iter()
            .find(|r| r.rule_id == "JS-NO-EVAL-1")
            .map(|r| r.headline.clone())
            .expect("the not-assessed row must still be exported");

        let coverage = sheet_cell_strings(&bytes, "Not checked");
        assert!(
            coverage.iter().any(|s| s == "Rule could not be completed"),
            "Not checked must carry the not-assessed rows: {coverage:#?}"
        );
        assert!(
            coverage
                .iter()
                .any(|s| s == "An external analysis tool it depends on could not run"),
            "the structured reason must render in client language, not as `tool_failed`: \
             {coverage:#?}"
        );
        assert!(
            coverage.contains(&na_headline),
            "the row's own headline must render verbatim or artifact parity breaks: \
             {na_headline:?} not in {coverage:#?}"
        );
        assert!(
            !coverage
                .iter()
                .any(|s| s.contains("not_assessed") || s.contains("tool_failed")),
            "no raw wire tag in a client-facing cell: {coverage:#?}"
        );

        let findings = sheet_cell_strings(&bytes, "All problems");
        assert!(
            !findings.contains(&na_headline),
            "a not-assessed row must not take equal billing with the defects"
        );

        // The producer's own diagnostic reaches `json/inspection.json` (machine-readable) and NO
        // cell of the workbook.
        let shared = read_zip_entry(&bytes, "xl/sharedStrings.xml");
        assert!(
            !shared.contains("ENOENT") && !shared.contains("eslint exited 2"),
            "the producer's raw diagnostic must not reach the client-facing workbook (G3)"
        );
        let na_json = serde_json::to_value(
            export
                .findings
                .iter()
                .find(|r| r.rule_id == "JS-NO-EVAL-1")
                .unwrap(),
        )
        .unwrap();
        assert_eq!(na_json["reason"], "tool_failed");
        assert!(
            na_json["reason_detail"]
                .as_str()
                .unwrap_or_default()
                .contains("ENOENT"),
            "the diagnostic is not lost — it stays in the machine-readable export: {na_json}"
        );
    }

    /// req_pass3 / req_g3: Coverage opens with ONE concise, client-facing summary line, and
    /// its "how we checked" cells speak the Index legend's vocabulary rather than our own
    /// internal citation-kind tokens.
    ///
    /// Zach's G3 ruling: "coverage IS client-facing, but concise and useful, not exhaustive.
    /// A one-line summary, written for a client, never an internal diagnostic dump."
    ///
    /// FAILS BEFORE THE CHANGE, two ways, both verified: (1) the sheet opened directly on a
    /// header row with no summary of any kind — `We checked …` appeared nowhere; (2) the
    /// `Citation Kind` column wrote `row.citation_kind` verbatim, so `grounded` — a token from
    /// our own taxonomy that appears in no legend and in no other cell of this workbook — was
    /// rendered straight into a client-facing cell.
    #[tokio::test]
    async fn req_pass3_coverage_opens_with_a_concise_client_summary_and_no_internal_taxonomy() {
        // The REAL corpus, because "no internal taxonomy leaks" is only a meaningful claim
        // over rules that actually resolve a grounded citation — the leak was the raw
        // `grounded` token, and a corpus-less fixture can never produce one.
        let corpus_path = camerata_rules::corpus_path();
        let (corpus, errors) = camerata_rules::load_corpus_lenient(&corpus_path).await;
        assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");
        let f = finding(
            "SUPABASE-RLS-ENABLED-1",
            "supabase/migrations/1.sql",
            3,
            "critical",
        );
        let report = report_with(
            vec![f],
            vec!["SUPABASE-RLS-ENABLED-1", "SEC-NO-HARDCODED-SECRETS-1"],
        );
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &empty_opts(),
        )
        .unwrap();

        let mut coverage = sheet_cell_strings(&bytes, "Rules checked");
        let start_here = sheet_cell_strings(&bytes, "Start here");
        let summary = start_here
            .iter()
            .find(|s| s.starts_with("We checked "))
            .unwrap_or_else(|| {
                panic!("Start here must carry a one-line client summary: {start_here:#?}")
            })
            .clone();
        coverage.extend(start_here);
        let summary = &summary;
        assert!(
            summary.contains("2 rules") && summary.contains("found clean"),
            "the summary must actually say what was checked and what came back clean: \
             {summary:?}"
        );
        assert_eq!(
            coverage
                .iter()
                .filter(|s| s.starts_with("We checked "))
                .count(),
            1,
            "ONE line, not a paragraph per rule — G3's whole point"
        );

        // A result cell reads as a statement, not a bare integer a client has to interpret.
        assert!(
            coverage.iter().any(|s| s == "Clean"),
            "a clean rule must say so in words: {coverage:#?}"
        );
        assert!(
            coverage.iter().any(|s| s == "Found 1 place"),
            "a rule that fired must say how many places: {coverage:#?}"
        );

        // No internal taxonomy: `grounded`/`advisory` are our citation kinds, not a client's
        // vocabulary, and the Index legend defines these words instead.
        assert!(
            coverage.iter().any(|s| s == "Deterministic"),
            "how-we-checked must use the Glossary's own vocabulary: {coverage:#?}"
        );
        for leak in ["grounded", "advisory", "Citation Kind"] {
            assert!(
                !coverage.iter().any(|s| s == leak),
                "{leak:?} is internal vocabulary and must not reach a Coverage cell: \
                 {coverage:#?}"
            );
        }
    }

    /// req_pass3 / req_g3: the Coverage summary reads like a sentence a human wrote, in every
    /// case a client can actually hit — including the two that a single format template gets
    /// wrong and that a healthy codebase sees most often.
    ///
    /// Found by RENDERING the sheet and reading it, not by a failing assertion: a template
    /// produced "0 found something to look at; the other 3 were checked and found clean",
    /// which is the exact register G3's ruling rules out ("a one-line summary, WRITTEN FOR A
    /// CLIENT"). Pinned here so the branches cannot silently collapse back into one template.
    ///
    /// FAILS BEFORE THE CHANGE: `coverage_summary_line` did not exist — the Coverage sheet
    /// had no summary of any kind.
    #[test]
    fn req_pass3_coverage_summary_reads_as_a_sentence_in_every_degenerate_case() {
        use crate::report_export::rule_results::{ResultTally, RuleResult};
        // One rule: what came of it and whether it has a gap.
        let coverage_summary_line = |rules: &[(RuleResult, bool)], multi_repo| {
            super::coverage_summary_line(ResultTally::of(rules.iter().copied()), multi_repo)
        };
        let row = |n: usize| {
            if n > 0 {
                (RuleResult::Found, false)
            } else {
                (RuleResult::Clean, false)
            }
        };
        let gap = || (RuleResult::NotChecked, true);

        // Nothing checked at all: never a sentence with a 0 in it pretending to be a result.
        assert_eq!(
            coverage_summary_line(&[], false),
            "No rules were recorded as checked for this inspection."
        );

        // The healthy case: no "0 found something to look at".
        let all_clean = coverage_summary_line(&[row(0), row(0), row(0)], false);
        assert_eq!(
            all_clean,
            "We checked 3 rules against this codebase; every one came back clean."
        );
        assert!(
            !all_clean.contains('0'),
            "no bare zero in the clean case: {all_clean:?}"
        );

        // Everything fired: no "the other 0 were checked and found clean".
        let none_clean = coverage_summary_line(&[row(2), row(1)], false);
        assert_eq!(
            none_clean,
            "We checked 2 rules against this codebase, and every one found something to look at."
        );

        // Singulars agree, and the not-assessed clause is appended rather than replacing the
        // summary — a rule that could not be evaluated is extra honesty, not a substitute for
        // saying what WAS checked.
        let one = coverage_summary_line(&[row(1), gap()], false);
        assert!(
            one.starts_with("We checked 1 rule against this codebase")
                && one.contains("A further 1 could not be fully checked in this inspection and is named on the Not checked sheet"),
            "{one:?}"
        );
        let mixed = coverage_summary_line(&[row(1), row(0), row(0), gap(), gap()], false);
        assert_eq!(
            mixed,
            "We checked 3 rules against this codebase. 1 found something to look at; the other \
             2 were checked and found clean. A further 2 could not be fully checked in this \
             inspection and are named on the Not checked sheet, with the reason."
        );

        // Nothing ran: the line never says clean.
        let nothing_ran = coverage_summary_line(&[gap(), gap()], false);
        assert_eq!(
            nothing_ran,
            "No rules were recorded as checked for this inspection. A further 2 could not be \
             fully checked in this inspection and are named on the Not checked sheet, with the \
             reason."
        );
        // A rule the model judged unmet but harmless is checked and never counted as clean.
        assert_eq!(
            coverage_summary_line(
                &[
                    row(0),
                    (RuleResult::NotShownClean, false),
                    (RuleResult::NothingToCheck, false)
                ],
                false
            ),
            "We checked 2 rules against this codebase. 0 found something to look at, 1 came back \
             clean and 1 had nothing to report and is not counted as clean. 1 had nothing to \
             check here."
        );
        // A rule that found something and was not checked everywhere is counted once in each
        // sentence, and the second never calls it a further one.
        assert_eq!(
            coverage_summary_line(&[(RuleResult::Found, true), row(0), gap()], false),
            "We checked 2 rules against this codebase. 1 found something to look at; the other 1 \
             was checked and found clean. 2 rules could not be fully checked in this inspection and \
             are named on the Not checked sheet, with the reason; 1 of them also found something."
        );
        assert_eq!(
            coverage_summary_line(&[(RuleResult::Found, true), row(0)], false),
            "We checked 2 rules against this codebase. 1 found something to look at; the other 1 \
             was checked and found clean. 1 rule could not be fully checked in this inspection and \
             is named on the Not checked sheet, with the reason; it also found something."
        );
    }

    /// req_pass3 (C5 across the restructure): absorbed merge sites stay visible on the NEW
    /// sheets too.
    ///
    /// C5 was a shipped defect — an absorbed site reached no artifact, so an over-merge was
    /// observationally identical to a detection miss. W7 fixed it for the findings sheet with
    /// the "Sites" and "Also found at" columns. Moving rows to new sheets re-opens exactly
    /// that hole for every row that moved, so the Deviations sheet's "Where" column and the
    /// Conventions sheet's "Sites"/"Also found at" columns are asserted here directly.
    ///
    /// FAILS BEFORE THE CHANGE: neither sheet existed, so an absorbed site under a deviation
    /// or a convention row had no column on any sheet that could show it.
    #[test]
    fn req_pass3_absorbed_merge_sites_stay_visible_on_the_new_sheets() {
        use camerata_api_types::audit::{ConventionObservedKind, DeviationKind, FindingKind};
        let loc = |line: usize, consequence: bool| {
            crate::onboard::MergedLocation::site(
                "owner/repo".to_string(),
                "src/api/users.rs".to_string(),
                line,
                "ARCH-API-VERSIONING-1".to_string(),
                "router.get(\"/users\", …)".to_string(),
                consequence,
            )
        };
        let mut dev = kinded(
            finding("ARCH-API-VERSIONING-1", "src/api/users.rs", 4, "medium"),
            FindingKind::Deviation(DeviationKind {
                deviating_sites: 3,
                assessed_sites: Some(47),
                convention_option_id: None,
                convention_label: "URI-versioned endpoints".to_string(),
                standard_source: None,
                differs_from_default: None,
                following_sites: None,
            }),
        );
        dev.also_locations = vec![loc(18, false), loc(31, true)];

        let mut conv = kinded(
            finding("ARCH-PAGINATION-1", "src/api/list.rs", 7, "info"),
            FindingKind::ConventionObserved(ConventionObservedKind {
                convention_option_id: "cursor".to_string(),
                convention_label: "Cursor pagination".to_string(),
                standard_source: None,
                differs_from_default: None,
                other_places: 0,
                open_places: 0,
                checked_places: None,
            }),
        );
        conv.also_locations = vec![crate::onboard::MergedLocation::site(
            "owner/repo".to_string(),
            "src/api/search.rs".to_string(),
            22,
            "ARCH-PAGINATION-1".to_string(),
            "cursor".to_string(),
            false,
        )];

        let report = report_with(vec![dev, conv], vec![]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();

        let where_cell = cell_by_header(&bytes, "Departures", "Where", 1);
        for site in ["src/api/users.rs:4", "src/api/users.rs:18"] {
            assert!(
                where_cell.contains(site),
                "the Deviations sheet must name every deviating site, missing {site}: \
                 {where_cell:?}"
            );
        }
        assert!(
            where_cell.contains("src/api/users.rs:31 (also affected)"),
            "a consequence site must be labeled, same wording as the findings sheet: \
             {where_cell:?}"
        );
        assert!(
            !where_cell.contains("ARCH-API-VERSIONING-1"),
            "this cell is client-facing: no raw rule ids (C4-P4): {where_cell:?}"
        );
        assert_eq!(
            number_by_header(&bytes, "Departures", "Places departing", 1),
            3.0,
            "all three sites count toward the numerator, absorbed ones included"
        );

        assert_eq!(
            number_by_header(&bytes, "Your conventions", "Places looked at", 1),
            2.0,
            "the Conventions sheet's Sites column counts the absorbed site too"
        );
        let also = cell_by_header(&bytes, "Your conventions", "Also found at", 1);
        assert_eq!(
            also, "src/api/search.rs:22",
            "the Conventions sheet must keep the 'Also found at' column C5 added"
        );
    }

    /// req_pass3: the four named worksheets are STRUCTURAL — they exist even when a scan
    /// produced nothing for them, each saying so in a line a client can read.
    ///
    /// A vanishing tab reads as "we never looked"; an empty tab with a sentence reads as "we
    /// looked and there was none". The latter is the only honest one, and it is the same
    /// reason Dependencies and False Positives already render when empty.
    ///
    /// FAILS BEFORE THE CHANGE: `name="Deviations"` and `name="Conventions"` did not exist in
    /// any workbook, empty or not.
    #[test]
    fn req_pass3_the_four_named_sheets_exist_even_when_a_scan_finds_nothing() {
        let report = report_with(vec![], vec![]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .expect("a zero-finding scan must still export");
        let workbook_xml = read_zip_entry(&bytes, "xl/workbook.xml");
        for name in [
            "Start here",
            "All problems",
            "Departures",
            "Your conventions",
            "Rules checked",
            "Not checked",
        ] {
            assert!(
                workbook_xml.contains(&format!("name=\"{name}\"")),
                "the {name} sheet must exist even on an empty scan: {workbook_xml}"
            );
        }
        assert!(
            sheet_cell_strings(&bytes, "Departures").iter().any(|s| s
                == "No departures from your own conventions were identified in this inspection."),
            "an empty Departures sheet must say so rather than look broken"
        );
        assert!(
            sheet_cell_strings(&bytes, "Your conventions")
                .iter()
                .any(|s| s.starts_with("This inspection derived no conventions.")),
            "an empty Conventions sheet must say so rather than look broken"
        );
    }

    /// req_pass3: no internal pipeline vocabulary reaches a cell on any of the new
    /// client-facing sheets.
    ///
    /// Merge, dedup, ledger, pass names and bucket identifiers are how WE talk about the
    /// engine. A client reads this workbook. Checked per SHEET (the shared-strings pool is
    /// workbook-wide, so a pool-level check could not make this claim about a sheet).
    ///
    /// FAILS BEFORE THE CHANGE for `grounded` on the Coverage sheet (the `Citation Kind`
    /// column wrote the raw citation kind), which is why that token is in the list.
    #[tokio::test]
    async fn req_pass3_no_internal_pipeline_vocabulary_on_the_client_facing_sheets() {
        // The REAL corpus and real audited rule ids, deliberately: a corpus-less fixture
        // resolves every citation to "advisory", so the `grounded` leak the Coverage sheet
        // actually had would be UNREACHABLE and this test would pass vacuously on the
        // unfixed code. Verified: with the raw citation-kind cell restored, this test goes
        // red on `grounded` only because of this corpus.
        let corpus_path = camerata_rules::corpus_path();
        let (corpus, errors) = camerata_rules::load_corpus_lenient(&corpus_path).await;
        assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");
        let report = report_with(
            all_five_kinds(),
            vec!["SUPABASE-RLS-ENABLED-1", "SEC-NO-HARDCODED-SECRETS-1"],
        );
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            Some(&corpus),
            &empty_opts(),
        )
        .unwrap();

        const FORBIDDEN: [&str; 12] = [
            "merge",
            "merged",
            "dedup",
            "ledger",
            "do_now",
            "do_next",
            "grounded",
            "convention_observed",
            "no_convention",
            "not_assessed",
            "pass_failed",
            "also_locations",
        ];
        for sheet in [
            "Departures",
            "Your conventions",
            "Rules checked",
            "Not checked",
        ] {
            for cell in sheet_cell_strings(&bytes, sheet) {
                let lower = cell.to_ascii_lowercase();
                for token in FORBIDDEN {
                    assert!(
                        !lower.contains(token),
                        "the {sheet} sheet leaks internal vocabulary {token:?} into a \
                         client-facing cell: {cell:?}"
                    );
                }
            }
        }
    }

    /// req_pass3: Start here orients a client across the tabs: it counts the rows of the sheet
    /// each kind lives on, and an UNCLASSIFIED row is visible by its own `unspecified` kind in
    /// the technical band rather than folded into the defects.
    ///
    /// A5.6's backfill rule is that an absent kind is surfaced as a gap, never silently
    /// counted as a defect.
    #[test]
    fn req_pass3_start_here_counts_each_sheet_and_unclassified_rows_stay_visible() {
        let report = report_with(all_five_kinds(), vec![]);
        let bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &report.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        let start = crate::release_gate::xlsx_sheet_grid(&bytes, "Start here").unwrap();
        let count_of = |sheet: &str| -> usize {
            start
                .iter()
                .find(|r| r.first().is_some_and(|c| c == sheet))
                .and_then(|r| r.get(2))
                .and_then(|c| c.parse().ok())
                .unwrap_or_else(|| panic!("Start here does not count {sheet:?}: {start:#?}"))
        };
        assert_eq!(count_of("All problems"), 3, "defect + deviation + unmapped");
        assert_eq!(count_of("Your conventions"), 2, "followed + none adopted");
        let kinds = column_by_header(&bytes, "All problems", "Kind");
        assert_eq!(
            kinds.iter().filter(|k| *k == "unspecified").count(),
            1,
            "the unmapped row is visible by its kind: {kinds:?}"
        );

        // And `unspecified` appears ONLY when there is such a row, so that its presence means
        // something rather than being a permanent label a reader learns to skip.
        let clean = report_with(
            vec![kinded(
                finding("SEC-INJECTION-1", "src/orders.rs", 10, "critical"),
                camerata_api_types::audit::FindingKind::Defect,
            )],
            vec![],
        );
        let clean_bytes = build_workbook(
            &crate::report_export::ReviewedReport::unreviewed(
                &clean.clone().seal(),
                &HashMap::new(),
            ),
            None,
            &empty_opts(),
        )
        .unwrap();
        assert!(
            !column_by_header(&clean_bytes, "All problems", "Kind")
                .iter()
                .any(|s| s == "unspecified"),
            "with every row kinded, no row is unspecified"
        );
    }
}
