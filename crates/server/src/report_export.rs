//! PDF audit-report export (brownfield audit hardening, Pass B).
//!
//! See `docs/design/2026-07-23_brownfield-audit-report.md` Part 2. This module is
//! deliberately TINY — a serializer (`build_report_json`, pure, unit-tested) + a Typst
//! compiler (`compile_pdf`, the only I/O). It is NOT a report subsystem: no persistence,
//! no theming, no multi-format output, no LLM call in the export path. Re-exporting a
//! report re-derives it from `last_scan` + the dispositions the client POSTs; nothing is
//! stored server-side.
//!
//! # The trust feature: the citation join (§4.4)
//! A [`crate::onboard::Finding`] carries only a bare `rule_id`. [`resolve_citation`] joins
//! that id against the loaded rule corpus (`camerata_rules::RuleSet`) to recover the
//! CWE/OWASP/RFC/linter sources a grounded rule cites (e.g. `SEC-NO-UNSAFE-DESERIALIZATION-1`
//! cites OWASP's Deserialization Cheat Sheet — see `crates/rules/principles/universal/
//! sec-no-unsafe-deserialization-1.toml`). A preview finding (the scan-time deterministic
//! tool pass) is labeled with the real tool that enforces it even absent a corpus entry.
//! Anything else (a free-text/AI-tier rule id the corpus never saw) is honestly labeled
//! "AI-advisory, model-inferred." — never dressed up as grounded.
//!
//! # FP exclusion (the explicit ask)
//! A finding the auditor dispositioned `FalsePositive` is excluded from EVERY section
//! (curated findings, matrix, scorecard) and counted exactly once, in the methodology
//! line — see [`build_report_json`]'s doc comment for the full partitioning rule.

use std::collections::HashMap;
use std::time::Duration;

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::dep_audit::DEP_AUDIT_RULE_ID;
use crate::onboard::{Finding, ScanReport};
use crate::release_gate::ReleaseAssembly;

// ── Client-supplied inputs ──────────────────────────────────────────────────────

/// One finding's client-local triage disposition, as POSTed by the export button.
/// Deliberately a plain string-keyed DTO (not `camerata_ui_core::triage::TriageState`
/// directly) because `camerata-server` does not depend on `camerata-ui-core` (that crate
/// is UI-only). The string values are EXACTLY the variant names `TriageState`/
/// `TechDebtBucket`'s derived `Serialize` emits — `state` is one of `"Unresolved"` |
/// `"Ignored"` | `"TechDebt"` | `"FalsePositive"`; `bucket` is `"Later"` | `"Now"` (only
/// meaningful when `state == "TechDebt"`). An absent or unrecognized `state` is treated as
/// `Unresolved` (fail-soft — never silently drops a finding from the report).
#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
pub struct DispositionWire {
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub bucket: String,
    /// Whether a real client has actually confirmed this `Ignored` disposition (e.g. "yes,
    /// this is defense-in-depth only"). Defaults to `false` — the SAFE default, since most
    /// dispositions come from the auditor's own judgment before any client conversation has
    /// happened. See `disposition_label`: an `Ignored` finding with this `false` NEVER
    /// renders as if a client confirmed it, however confident `reason`'s prose sounds — it
    /// renders "Needs client confirmation" instead. Only an explicit `true` (set once a real
    /// client conversation happened) unlocks the "Accepted risk: {reason}" wording.
    #[serde(default)]
    pub confirmed_by_client: bool,
}

/// Client-authored report framing. Nothing here is inferred — the auditor types it (or
/// leaves it blank; every field degrades to an empty/omitted value in the template).
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ReportOptions {
    /// Who the report is prepared FOR: the cover's "Prepared for" line and the confidentiality
    /// marking on every page and sheet. Server-populated from the project's inspection setup
    /// (`Project::client_name`), never client-supplied (`serde(skip)`), so every export of a
    /// project names the same client. A blank name blocks the export ([`require_client_name`]).
    #[serde(skip)]
    pub client_name: String,
    #[serde(default)]
    pub project_title: String,
    #[serde(default)]
    pub prepared_by: String,
    #[serde(default)]
    pub executive_summary_override: Option<String>,
    /// The AUDITING AGENCY's own brand (e.g. "Cantus Works") — distinct from `client_name`
    /// (who the report is prepared FOR). Owner's hard constraint (2026-09-13 branding pass):
    /// Camerata is the licensable application; the agency running it is not Camerata's to
    /// name. Blank here falls through to the `CAMERATA_REPORT_BRAND` env var
    /// ([`apply_env_defaults`]), then to no brand at all — never a baked-in literal. See
    /// [`resolve_brand`].
    #[serde(default)]
    pub brand: String,
    /// The option every rule was inspected with, as [`crate::run_options::for_report`] makes
    /// it: the `resolve_fix` fallback source for a finding with no `evaluated_option_id`
    /// (see its doc comment). Read it with [`crate::run_options::of`]: one rule can have another
    /// option in another repository. NEVER sent by the export dialog client-side (the client has
    /// no business knowing this); the export handlers populate it server-side before calling
    /// `build_report_json`/`build_workbook`/`build_findings_export`.
    /// `#[serde(default)]` so a client that omits it (every real client) degrades to an empty
    /// map, i.e. `resolve_fix` falls straight through to the corpus default — today's exact
    /// behavior for any project this feature hasn't touched.
    #[serde(default)]
    pub chosen_options: std::collections::HashMap<String, String>,
    /// The backend and provider that ran the inspection, for the manifest and README
    /// provenance. Server-populated, never client-supplied (`serde(skip)`).
    #[serde(skip)]
    pub model: Option<crate::ModelRecord>,
    /// Every repo the project holds, in the project's order. Server-populated from the project,
    /// never client-supplied (`serde(skip)`). The package assembly refuses a report that covers
    /// fewer repos than this ([`require_all_repos`]); empty means the caller names no project
    /// (a one-off inspection) and only the report's own `repos_not_inspected` is checked.
    #[serde(skip)]
    pub expected_repos: Vec<String>,
    /// Changes the review screen has made that the decision store does not hold yet. The export
    /// dialog lists them from the write-through queue; the release gate refuses to export while
    /// any exist, because the store (what the export reads) would still carry the earlier
    /// decision. Empty for every other caller.
    #[serde(default)]
    pub unsynced_changes: Vec<camerata_api_types::decisions::UnsyncedChange>,
    /// The export is for the operator's own review (the project is not a client engagement, or
    /// `camerata inspect --internal`). Only an internal export may be made from a run that did not
    /// complete, and it is then marked INTERNAL INCOMPLETE on the cover and in `json/inspection.json`.
    /// Server-populated, never client-supplied (`serde(skip)`).
    #[serde(skip)]
    pub internal: bool,
    /// The folders on the operator's machine that hold a clone or a scan copy of the project's
    /// repos. The release gate refuses a client package that names one of them, beside the home
    /// directory, the state folders and the temp folder it works out for itself. Server-populated,
    /// never client-supplied (`serde(skip)`); empty for a caller that knows none.
    #[serde(skip)]
    pub operator_roots: Vec<std::path::PathBuf>,
}

/// Env var that makes `camerata inspect` write the operator's triage log beside the export zip
/// when set to `1` or `true`. It never adds anything to the package: the client package carries no
/// triage log, whatever is set (see `xlsx_export::triage_log`). Unset means no file.
pub const EXPORT_TRIAGE_LOG_ENV: &str = "CAMERATA_EXPORT_TRIAGE_LOG";

/// Env var carrying the STANDING default for [`ReportOptions::brand`] when the export dialog
/// doesn't POST one. Brand-neutral name (not `CANTUS_*`) so a future Camerata licensee sets
/// their OWN agency's value here without touching Camerata source — see the "Branding" section
/// of `docs/design/2026-09-13_audit-deliverable-review-fixes.md`.
pub const REPORT_BRAND_ENV: &str = "CAMERATA_REPORT_BRAND";

/// Env var carrying the standing default for [`ReportOptions::prepared_by`]. Same precedence
/// and neutrality rationale as [`REPORT_BRAND_ENV`].
pub const REPORT_PREPARED_BY_ENV: &str = "CAMERATA_REPORT_PREPARED_BY";

/// The cover title (and PDF metadata title) when no brand resolves at all — no agency name,
/// and NEVER the word "Camerata" (Camerata is the instrument, named only in Methodology; see
/// the Branding section of the design doc). Exported so the template-generation site and any
/// test asserting on the exact fallback string share one literal.
///
/// P6 (2026-09-29): the product is "Codebase Inspection" — client-facing copy says
/// "inspection"/"Inspection", never "audit"/"Audit" (internal code identifiers, rule ids, and
/// doc-comment cross-references are exempt; see the product-hardening plan's P6 section).
pub const NEUTRAL_COVER_TITLE: &str = "Codebase Inspection Report";

/// The standing default for [`ReportOptions::prepared_by`] / [`REPORT_PREPARED_BY_ENV`] when
/// NEITHER resolves to a non-blank value — P6 (2026-09-29): the cover's "Prepared by" row must
/// NEVER render "N/A" (promise 1: "one person reads every finding and signs the report"), so
/// the ultimate fallback is a real name, not an empty string. A per-report `prepared_by` or the
/// env var still wins over this (see [`resolve_prepared_by`]'s precedence).
pub const DEFAULT_PREPARED_BY: &str = "Zachary Ernst, Cantus Works";

/// The brand the bundled logo files (`docs/design/brand/`) belong to. The mark renders on a
/// report only when its resolved brand is this one ([`brand_kit_matches`]); the colours and
/// type of the W27 template apply to every report, the logo does not.
pub const BRAND_KIT_NAME: &str = "Cantus Works";

/// Whether `brand` (the resolved [`ReportOptions::brand`], `None` for no brand) is the bundled
/// brand kit's, ignoring case and surrounding whitespace.
pub(crate) fn brand_kit_matches(brand: Option<&str>) -> bool {
    brand.is_some_and(|b| b.trim().eq_ignore_ascii_case(BRAND_KIT_NAME))
}

/// Precedence resolver: the per-report field wins when non-blank, else the env value when
/// non-blank, else `None`/empty. Pure — takes the env value as an explicit `Option<&str>`
/// rather than calling `std::env::var` itself, so it stays unit-testable without mutating real
/// process env state (which parallel `cargo test` threads would otherwise race on). Shared by
/// [`resolve_brand`] and [`resolve_prepared_by`].
fn resolve_with_env_default(field: &str, env: Option<&str>) -> Option<String> {
    let field = field.trim();
    if !field.is_empty() {
        return Some(field.to_string());
    }
    env.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Resolve the report's brand per the owner's precedence: per-report `ReportOptions::brand` >
/// `CAMERATA_REPORT_BRAND` env var > no brand (`None`). `None` means the cover/footer/PDF
/// title must render the brand-neutral fallback ([`NEUTRAL_COVER_TITLE`]) with no agency name
/// and no "Camerata" literal — never a fabricated brand.
pub(crate) fn resolve_brand(opts: &ReportOptions, env_brand: Option<&str>) -> Option<String> {
    resolve_with_env_default(&opts.brand, env_brand)
}

/// Resolve the report's "prepared by" line: per-report `ReportOptions::prepared_by` >
/// `CAMERATA_REPORT_PREPARED_BY` env var > [`DEFAULT_PREPARED_BY`]. P6 (2026-09-29): the last
/// step used to be an empty string, which the cover table's `or_na` rendered as "Prepared by
/// N/A" — a report promising "one person reads every finding and signs the report" must never
/// say nobody prepared it, so the floor is a real name now, never blank.
pub(crate) fn resolve_prepared_by(opts: &ReportOptions, env_prepared_by: Option<&str>) -> String {
    resolve_with_env_default(&opts.prepared_by, env_prepared_by)
        .unwrap_or_else(|| DEFAULT_PREPARED_BY.to_string())
}

impl ReportOptions {
    /// Fold the `CAMERATA_REPORT_BRAND`/`CAMERATA_REPORT_PREPARED_BY` env vars into this
    /// struct's blank fields, IN PLACE. Call this exactly ONCE, at the HTTP boundary (the
    /// `/audit-report` and `/product-export` handlers in `lib.rs`), BEFORE `build_report_json`
    /// — that keeps `build_report_json` itself free of direct env access (pure, no I/O, per
    /// its own doc comment) while still honoring the env-default precedence end to end. Real
    /// `std::env::var` reads live here, not in [`resolve_brand`]/[`resolve_prepared_by`], so
    /// those stay unit-testable with explicit values.
    pub fn apply_env_defaults(&mut self) {
        self.brand = resolve_brand(self, std::env::var(REPORT_BRAND_ENV).ok().as_deref())
            .unwrap_or_default();
        self.prepared_by =
            resolve_prepared_by(self, std::env::var(REPORT_PREPARED_BY_ENV).ok().as_deref());
    }
}

/// Whether the [`EXPORT_TRIAGE_LOG_ENV`] value asks for the operator's triage log file: `1` or
/// `true` (any case), nothing else. Split out so it is testable without touching the process environment.
pub fn triage_log_env_on(value: Option<&str>) -> bool {
    value.is_some_and(|v| {
        let v = v.trim();
        v == "1" || v.eq_ignore_ascii_case("true")
    })
}

/// C4-R3: zero-width and byte-order-mark code points. None of these carry any visual
/// information in ANY of the three report artifacts (the Typst-rendered PDF, `json/inspection.json`,
/// the xlsx workbook) — their only observable effect is to silently corrupt an otherwise
/// identical-looking string for exact-match search/grep/diff/copy-paste. A scanned repo CAN
/// legitimately contain one of these in a file name or a pasted snippet (adversarial or just
/// odd source encoding); this list is also what the PDF template's own `breakable()` helper
/// must never introduce as a side effect of wrapping a long path (see that function's doc
/// comment in `templates/audit_report.typ`).
const ZERO_WIDTH_CODEPOINTS: [char; 6] = [
    '\u{00AD}', // soft hyphen: invisible unless a line breaks at it
    '\u{200B}', // zero width space
    '\u{200C}', // zero width non-joiner
    '\u{200D}', // zero width joiner
    '\u{FEFF}', // BOM / zero width no-break space
    '\u{2060}', // word joiner
];

/// Strip every [`ZERO_WIDTH_CODEPOINTS`] character out of `s`, borrowing unchanged when none
/// are present (the overwhelming common case) so this is free to call defensively.
pub(crate) fn strip_zero_width(s: &str) -> std::borrow::Cow<'_, str> {
    if s.chars().any(|c| ZERO_WIDTH_CODEPOINTS.contains(&c)) {
        std::borrow::Cow::Owned(
            s.chars()
                .filter(|c| !ZERO_WIDTH_CODEPOINTS.contains(c))
                .collect(),
        )
    } else {
        std::borrow::Cow::Borrowed(s)
    }
}

/// Model-written (or reviewer-written) prose as a client reads it: no em dash, no en dash, no
/// multiplication sign ([`crate::client_text::plain`]) and no "line 0" for a problem in a whole
/// file ([`crate::client_text::whole_file_places`]).
pub(crate) fn client_prose(text: &str) -> String {
    crate::client_text::whole_file_places(&crate::client_text::plain(text)).into_owned()
}

/// A finding's `detail` as a client reads it. The parser joins a title to its explanation with
/// the engine's own separator (`ai_audit::HEADLINE_SEP`, an em dash that the detail stage splits
/// on again); a client reads "Title: explanation", or "Title. Borderline: explanation" when the
/// explanation opens with a label, and never the separator.
pub(crate) fn client_detail(detail: &str) -> String {
    let joined = match detail.split_once(crate::ai_audit::HEADLINE_SEP) {
        Some((title, rest)) => {
            let (title, rest) = (title.trim_end(), rest.trim_start());
            if title.is_empty() {
                rest.to_string()
            } else if rest.is_empty() {
                // A title with no explanation keeps the colon that says so (the content check
                // reads it as an empty explanation); a reviewer holds such a row.
                format!("{}:", title.trim_end_matches([':', '.']))
            } else if title.ends_with(['.', '!', '?', ':']) {
                format!("{title} {rest}")
            } else if crate::client_text::opens_with_label(rest) {
                format!("{title}. {rest}")
            } else {
                format!("{title}: {rest}")
            }
        }
        None => detail.to_string(),
    };
    client_prose(&joined)
}

/// Apply [`strip_zero_width`] (then secret redaction) to the [`Finding`]'s free-text fields that flow,
/// verbatim or near-verbatim, into every report artifact: `path` (the PDF's `raw()` path
/// rendering, the xlsx "Location" column, `json/inspection.json`'s `path` field), `snippet` (the PDF's
/// code block, and — for a dependency-advisory finding — the package name), `detail` (the
/// curated-finding body), and every `captures` value (substituted into authored remediation
/// text by [`instantiate_remediation`]). This is the ONE ingestion point both
/// [`build_report_json`] and `xlsx_export::partition_rows` call before doing anything else with
/// a scan's findings, so neither artifact can drift from the other on this invariant, and no
/// future field added to either builder needs its own copy of this defense.
pub(crate) fn sanitize_finding_text(finding: &Finding) -> Finding {
    let mut f = finding.clone();
    f.path = strip_zero_width(&f.path).into_owned();
    // `snippet` is the client's own code, verbatim: it is also the site key's fingerprint input.
    // Zero-width characters are stripped and secrets redacted below; nothing is rewritten.
    f.snippet = strip_zero_width(&f.snippet).into_owned();
    f.detail = client_detail(&strip_zero_width(&f.detail));
    for (name, v) in f.captures.iter_mut() {
        *v = strip_zero_width(v).into_owned();
        // The severity notes are model-written prose the exporters print: the same house
        // punctuation as every other model-written field, at this one ingestion point.
        if name == crate::severity_bounds::SEVERITY_ADJUSTMENTS_CAPTURE {
            *v = client_prose(v);
        }
    }
    // The three free-text fields this sanitizer used to miss, all of which reach the client:
    // the model-written fix (`fix_specific`), every absorbed evidence site's snippet, and the
    // severity rationale. This gap is exactly where the sweep exports' leaked keys sat.
    if let Some(fix) = f.fix_specific.as_mut() {
        *fix = client_prose(&strip_zero_width(fix));
    }
    if let Some(rationale) = f.calibration_rationale.as_mut() {
        *rationale = client_prose(&strip_zero_width(rationale));
    }
    for site in &mut f.also_locations {
        site.snippet = strip_zero_width(&site.snippet).into_owned();
        site.headline = client_prose(&site.headline);
    }
    // Zero-width characters are stripped FIRST so one inserted inside a key cannot hide it from
    // the detector; then the secret redaction (belt and braces: every producer already redacted
    // at construction, see `onboard::redact`). Idempotent.
    crate::onboard::redact::redact_finding(&mut f);
    f
}

/// Apply [`sanitize_finding_text`] to every finding in `report`, returning an owned clone — the
/// shared ingestion step for [`build_report_json`] and `xlsx_export::partition_rows`. Clones
/// the whole report (not just `findings`) so the caller can shadow its `report: &ScanReport`
/// parameter with the sanitized value and leave every other line in the function unchanged.
pub(crate) fn sanitize_report_findings(report: &ScanReport) -> ScanReport {
    let mut report = report.clone();
    // An inspection saved before PR 1123 keeps the sentences its producers wrote then; the
    // client reads them in today's words ([`crate::saved_words`]).
    crate::saved_words::put_report_in_todays_words(&mut report);
    for f in report.findings.iter_mut() {
        *f = sanitize_finding_text(f);
        // A report built in this process can still hold an old word; no client surface prints one.
        crate::finding_status::normalize(f);
    }
    report
}

/// The reviewer's decision on a dependency advisory and the words for it (#1691). `None` while
/// nobody has decided, and for one the baseline or a waiver carries, which its `status` says.
pub(crate) fn advisory_decision(
    f: &Finding,
    wire: Option<&DispositionWire>,
) -> Option<(Disposition, String)> {
    let disposition = classify(f, wire);
    if matches!(
        disposition,
        Disposition::Unresolved | Disposition::BaselineAccepted | Disposition::WaivedInline
    ) {
        return None;
    }
    let bucket = matrix_bucket(disposition, &normalize_severity(&f.severity), None);
    let label = row_disposition_label(
        f,
        disposition,
        wire.map_or("", |d| d.reason.as_str()),
        bucket,
        wire.is_some_and(|d| d.confirmed_by_client),
    );
    Some((disposition, label))
}

/// Whether the reviewer ruled `f` out.
pub(crate) fn ruled_out(dispositions: &HashMap<String, DispositionWire>, f: &Finding) -> bool {
    dispositions
        .get(&finding_key(f))
        .is_some_and(|d| d.state == "FalsePositive")
}

/// Stable identity for a `Finding`: its site key ([`camerata_api_types::site_key`]: repo, path,
/// rule and snippet fingerprint, ordinal; never the line). `camerata_ui_core::triage::
/// finding_key` is the same function over the UI's `FindingView`, so a disposition keyed off the
/// client's row looks up correctly here; `ui_and_server_site_key_agree_byte_for_byte` pins it.
/// A row whose key was never assigned ([`crate::inspections::backfill_site_keys`]) gets the
/// ordinal-0 key.
pub fn finding_key(f: &Finding) -> String {
    if !f.site_key.is_empty() {
        return f.site_key.clone();
    }
    camerata_api_types::site_key::site_key(&f.repo, &f.path, &f.rule_id, &f.snippet, 0)
}

// ── Effective disposition (status + wire, reconciled) ───────────────────────────

/// The report's own disposition classification — richer than the wire `DispositionWire`
/// because it also reconciles `Finding.status == "suppressed-baseline"` (a PRIOR onboarding
/// run's accepted debt, persisted independently of this scan's client-local triage map).
///
/// `pub(crate)`: shared with `xlsx_export` (product export, Pass C) so the workbook's own
/// partition pass reuses this SAME classification, never a re-derived copy — see that
/// module's doc comment.
///
/// `Serialize`: so `xlsx_export::FindingRow` (whose `disposition_kind: Option<Disposition>`
/// field feeds `json/inspection.json`, the product export's machine-readable sibling of the
/// workbook) can serialize this classification verbatim rather than re-deriving a string
/// form for JSON specifically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(crate) enum Disposition {
    /// No triage decision yet this session (the default for an absent/unrecognized entry).
    Unresolved,
    /// THE AFFIRMATIVE DISPOSITION (Pass 2 step 3): the auditor read this finding, judged it
    /// REAL, and it ships in the report as a live finding.
    ///
    /// Before this existed, every exit from `Unresolved` was a way of NOT shipping a row
    /// (`Ignored` accepts the risk, `TechDebt*` defers the fix, `FalsePositive` excludes it
    /// outright), so the only way to keep a finding live was to leave it undecided — and the
    /// export could not tell a finding the auditor had read and confirmed from one he had
    /// never opened. The product's first promise is that one person reads every finding and
    /// signs; this is the variant that puts data behind it.
    ///
    /// Semantically it is "real", NOT "scheduled" and NOT "accepted":
    ///
    /// * [`matrix_bucket`] gives it the SAME severity-derived quadrant an `Unresolved` row
    ///   gets. Confirming states that the finding is genuine, which is exactly what the
    ///   quadrant already assumed; it says nothing about when or whether to fix it.
    /// * it counts as STILL OPEN in the executive summary and the category scorecard, because
    ///   a confirmed-and-unfixed finding is outstanding work for the client.
    /// * it DOES flip [`ReviewState`] to `Reviewed` — unlike `BaselineAccepted`/`WaivedInline`
    ///   it is this session's human judgment, which is the whole point of it.
    ///
    /// Client-local, like `FalsePositive`: it is read out of the draft's disposition map by
    /// the export and commits nothing at Process (owner's Q2 ruling, 2026-10-12 — a durable
    /// per-finding record across engagements is a backend surface Pass 2 must not invent).
    Confirmed,
    /// Real, accepted risk — the client's `Ignored` disposition, this session.
    Ignored,
    /// Tech debt, pulled into the do-now bucket.
    TechDebtNow,
    /// Tech debt, planned for later.
    TechDebtLater,
    /// A pre-existing baseline suppression from a PRIOR run — accepted debt, but NOT a
    /// finding newly surfaced by this scan. Distinct from `Ignored` so the report never
    /// implies "the auditor just accepted this" when really "this was already accepted."
    BaselineAccepted,
    /// Waived at the code site by an inline `camerata:allow -- reason` comment. A reviewable,
    /// reasoned, in-diff acceptance — the linter-waiver equivalent of `BaselineAccepted`, kept
    /// distinct so the report can honestly say "waived in code" vs "carried in the baseline
    /// file". Lands in the Accepted matrix cell, NOT `Unresolved` (the bug this fixes: an
    /// inline-suppressed finding was being reported as still-open).
    WaivedInline,
}

impl Disposition {
    /// THE words for "accepted": the reviewer, a baseline record or a waiver took the risk, so
    /// there is nothing left to fix. A place that waits for a decision is still to do.
    pub(crate) fn is_accepted(self) -> bool {
        matches!(
            self,
            Self::Ignored | Self::BaselineAccepted | Self::WaivedInline
        )
    }
}

/// Classify one finding's effective disposition: `Finding.status` (baseline suppression,
/// a durable PRIOR decision) takes priority over an absent client disposition; an explicit
/// THIS-SESSION disposition from the client always wins over the status default, because it
/// represents the auditor's fresh, deliberate call (e.g. re-flagging a previously-suppressed
/// finding as tech debt this round). Unrecognized/malformed wire values fail soft to
/// `Unresolved` — never silently excluded.
///
/// `FalsePositive` is ALWAYS partitioned out before this is called (see `build_report_json`'s
/// partition loop) — a PDF export must never be able to panic the server on triage data, so a
/// future refactor that lets one slip through fails soft to `Unresolved` (debug-asserts in
/// debug builds so the invariant is still loud in tests/dev) rather than `unreachable!`.
///
/// Grading-cycle fix (2026-10-07): `BaselineAccepted` is a FALSE ATTESTATION unless a real
/// baseline record backs it — the client text ("pre-existing accepted debt (baseline
/// suppression)" / xlsx's "accepted in a PRIOR run") says someone already triaged and
/// accepted this exact finding. The ONLY legitimate producer of `status ==
/// "suppressed-baseline"` is `onboard::audit::classify_repo_findings`, which stamps it
/// strictly when a finding's `(rule_id, content fingerprint)` matches an entry actually
/// present in the repo's committed `.camerata/baseline.json` — and that classification pass
/// runs ONLY over the pre-preview finding set (`repo_findings`, before `merge_scan_preview`
/// appends anything). A PREVIEW/external-tool row (`finding.preview == true` — Semgrep,
/// Clippy, Ruff, ESLint rows from `scan_tools::run_scan_tools`/`preview_finding`) is appended
/// to the report AFTER that pass and so can NEVER have gone through real baseline matching,
/// no matter what its raw `status` string claims. Before this fix, `scan_tools::
/// preview_finding`/`note_finding` defaulted every preview row's `status` to
/// `"suppressed-baseline"` (meaning only "not yet wired into CI") and this function trusted
/// that string blindly — stamping "baseline accepted" on repos that had never been triaged
/// at all (3/4/6 rows across three graded fixtures, zero baseline file, zero waiver). A
/// preview row can therefore never classify as `BaselineAccepted` here, defense-in-depth,
/// even if some future producer repeats the same mistake: it downgrades to `Unresolved`
/// (open; still routes to `held` if another gate, e.g. `needs_review`, independently
/// applies) rather than shipping as an accepted disposition with no record behind it. See
/// `scan_tools::preview_finding`'s doc comment for the matching source-side fix, and
/// `tests::a_preview_finding_with_suppressed_baseline_status_is_never_baseline_accepted` for
/// the test-time guard.
pub(crate) fn classify(finding: &Finding, wire: Option<&DispositionWire>) -> Disposition {
    // W28: what the row's OWN STATUS implies, with no triage decision in play. Used both when
    // there is no wire entry and when there is one this version cannot read — see below.
    let from_status = || match finding.status.as_str() {
        s if crate::finding_status::is_carried_baseline(s) && !finding.preview => {
            Disposition::BaselineAccepted
        }
        s if crate::finding_status::is_waived_inline(s) => Disposition::WaivedInline,
        _ => Disposition::Unresolved,
    };

    let Some(d) = wire else {
        return from_status();
    };

    match d.state.as_str() {
        "Confirmed" => Disposition::Confirmed,
        "Ignored" => Disposition::Ignored,
        "TechDebt" => {
            if d.bucket == "Now" {
                Disposition::TechDebtNow
            } else {
                Disposition::TechDebtLater
            }
        }
        "FalsePositive" => {
            debug_assert!(
                false,
                "FalsePositive must be partitioned out before classify() is called; see \
                 build_report_json. Falling through to the status rather than panicking."
            );
            from_status()
        }
        // W28 — an UNRECOGNISED state falls back to the status, not to `Unresolved`.
        //
        // This arm used to return `Unresolved`, which renders "Open (recommended: …)". That
        // asserted a human judgment nobody made: an unrecognised state is a parse miss or a
        // producer from a different version, never a decision to leave the row open. On a
        // row whose own `status` reads `suppressed-baseline` it also made the export
        // self-contradicting, and the 2026-10-16 sweep shipped 38 rows in exactly that shape.
        //
        // A RECOGNISED state still wins over the status, above: an auditor who confirmed or
        // ignored a baseline-suppressed row made a real decision this session, and
        // overriding the suppression is what a disposition is for. The fallback applies only
        // where there is no decision to honour.
        _ => from_status(),
    }
}

/// P5: whether this export reflects an auditor's actual THIS-SESSION triage pass over the
/// findings, or is a raw, no-human-touch snapshot straight off the engine. Derived, never
/// client-supplied — see `build_report_json`'s partition loop, which flips this to `Reviewed`
/// the moment any finding carries an explicit `Ignored` / `TechDebt*` / `FalsePositive` wire
/// disposition. A pre-existing `BaselineAccepted` or `WaivedInline` disposition (both sourced
/// from `Finding.status`, a PRIOR/code-level fact rather than this session's human judgment —
/// see `classify`'s doc comment) does NOT flip this to `Reviewed`: those findings were never
/// looked at by anyone THIS run.
///
/// Gates two things:
/// - The narrative voice (`counts_prose::narrative`): `Raw` describes what the ENGINE did and never
///   claims a human reviewed or dispositioned anything; `Reviewed` describes the reviewer's
///   actual dispositions.
/// - The PDF's per-page "DRAFT: not yet reviewed" banner (`Raw` only) — see the Typst
///   template's `d.review_state` read.
///
/// See the codebase-inspection hardening notes' P5 section: the bug this
/// fixes is a raw (nobody-reviewed) export whose narrative said "N were reviewed... 0 were
/// dispositioned as false positives by the auditor" — a flat fabrication, since reviewing
/// something is precisely what had not happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewState {
    /// No finding in this scan carries an explicit THIS-SESSION auditor disposition.
    Raw,
    /// At least one finding carries an explicit THIS-SESSION auditor disposition
    /// (`Ignored` / `TechDebt{Now,Later}` / `FalsePositive`).
    Reviewed,
}

impl ReviewState {
    /// Whether the PDF's draft banner must render on every page.
    pub fn is_draft(self) -> bool {
        matches!(self, ReviewState::Raw)
    }
}

/// Human-facing disposition annotation shown next to each curated-finding site row.
///
/// `bucket` is this SAME finding's own `matrix_bucket(...)` result — passed in rather than
/// recomputed so the label and the matrix cell a finding actually lands in can never drift
/// apart. Only consulted for `Unresolved` (every other disposition already has its own fixed
/// bucket by construction; see `matrix_bucket`'s doc comment).
///
/// # Never fabricate a client disposition
/// A real inspection often ships before any client conversation has happened (e.g. a
/// pre-engagement scan of an OSS repo, or the very first draft of a fresh engagement) — there
/// is no "team" to have confirmed anything. `confirmed_by_client` (from `DispositionWire`,
/// default `false`) is the ONLY thing that unlocks "Accepted risk: {reason}" wording for an
/// `Ignored` finding; when it is `false` (the safe default), the reader sees "Needs client
/// confirmation" instead, no matter how confident the reviewer's own `reason` prose reads — the
/// reviewer's proposed rationale is still surfaced, but honestly attributed to the reviewer,
/// never invented as a client's words. This is a deliberate rendering constraint, not just a
/// fixture-content fix: the serializer itself cannot produce "confirmed" language without that
/// explicit flag.
///
/// Why a row held for a reviewer is waiting, in plain words for the client, or `None` when no
/// concrete reason applies. The three gates are checked in the order that decides the bucket:
/// no citation first, then no fix, then no effort estimate (see `effective_bucket`). Each reason
/// ends in the same call to action, because the row is in the "needs a decision" state until a
/// reviewer rules on it.
pub(crate) fn waiting_reason(
    uncited: bool,
    no_fix: bool,
    no_estimate: bool,
) -> Option<&'static str> {
    if uncited {
        Some("No outside standard supports this problem yet, so a reviewer must rule on it before you act.")
    } else if no_fix {
        Some("No fix is available for it yet, so a reviewer must rule on it before you act.")
    } else if no_estimate {
        Some("No effort estimate is available for it yet, so a reviewer must rule on it before you act.")
    } else {
        None
    }
}

/// [`waiting_reason`] for one finding: the three gates computed from the finding itself, so the
/// workbook reads the same reason the PDF's held rows print.
#[allow(
    clippy::too_many_arguments,
    reason = "the row, its gates' inputs and the project's chosen options"
)]
pub(crate) fn row_waiting_reason(
    finding: &Finding,
    disposition: Disposition,
    severity: &str,
    corpus: Option<&camerata_rules::RuleSet>,
    test_file_count: usize,
    chosen_option: Option<&str>,
    chosen_options: &std::collections::HashMap<String, String>,
    bucket: &str,
) -> Option<&'static str> {
    waiting_reason(
        is_uncited_ai_finding(finding, corpus),
        is_action_row_missing_a_fix_with(
            finding,
            disposition,
            severity,
            corpus,
            test_file_count,
            chosen_option,
            chosen_options,
        ),
        is_action_row_missing_an_estimate(
            finding,
            disposition,
            severity,
            corpus,
            test_file_count,
            chosen_option,
        ) && (bucket == "held" || bucket == "informational"),
    )
}

/// The disposition label of a row as the exports print it: a merged row's pointer, else a row the
/// reviewer decided by changing its severity themselves ("Severity set by the reviewer"), else
/// [`disposition_label`]. A severity edit is the row's decision (Zach, 2026-11-20), so it must not
/// read "Open". A row held for unverified evidence, junk text or a put-back cannot ship without a decision record, so
/// the label never hides those holds from the gate.
pub(crate) fn row_disposition_label(
    f: &Finding,
    disposition: Disposition,
    reason: &str,
    bucket: &str,
    confirmed_by_client: bool,
) -> String {
    if let Some(label) = overlay::merged_label(f) {
        return label.to_string();
    }
    if disposition == Disposition::Unresolved
        && overlay::reviewer_edited_field(f, camerata_api_types::edits::EditField::Severity)
    {
        return format!(
            "{} (recommended: {})",
            crate::xlsx_export::vocabulary::SEVERITY_SET_BY_REVIEWER,
            bucket_title(bucket)
        );
    }
    disposition_label(disposition, reason, bucket, confirmed_by_client)
}

/// No em/en dashes (house style for this client deliverable) — see `bucket_title`.
pub(crate) fn disposition_label(
    disposition: Disposition,
    reason: &str,
    bucket: &str,
    confirmed_by_client: bool,
) -> String {
    match disposition {
        // C5-4: a calibration hedge (any severity) reads as a distinct "held for review" call
        // to action, never the low-stakes "Convention to consider" wording the `informational`
        // appendix uses — a high/critical row the calibrator itself flagged debatable must never
        // read like a style note. C5-7: the `held` bucket now also carries a SECOND, unrelated
        // reason (a high/critical uncited AI-tier finding — see `is_uncited_ai_finding`), so
        // this label is deliberately reason-agnostic rather than naming "calibration"
        // specifically; the row's `why_waiting` states the concrete reason right next to it.
        Disposition::Unresolved if bucket == "held" => {
            format!(
                "{} (a human reviewer's judgment call is needed before this can be actioned)",
                crate::xlsx_export::vocabulary::NEEDS_A_DECISION
            )
        }
        Disposition::Unresolved if bucket == "informational" => {
            "Convention to consider (Info)".to_string()
        }
        Disposition::Unresolved => format!("Open (recommended: {})", bucket_title(bucket)),
        // The affirmative call, stated as the auditor's own and nobody else's. It names the
        // same recommended bucket an open row names — confirming establishes that the finding
        // is real, not when it gets fixed — but it says WHO decided, which is the difference
        // the reader cannot otherwise see.
        Disposition::Confirmed => {
            format!(
                "Confirmed by the reviewer (recommended: {})",
                bucket_title(bucket)
            )
        }
        Disposition::Ignored => {
            if confirmed_by_client {
                if reason.trim().is_empty() {
                    "Accepted risk".to_string()
                } else {
                    format!("Accepted risk: {reason}")
                }
            } else if reason.trim().is_empty() {
                "Needs client confirmation".to_string()
            } else {
                format!("Needs client confirmation (reviewer's proposed rationale: {reason})")
            }
        }
        Disposition::TechDebtNow => "Tech debt, resolve now".to_string(),
        Disposition::TechDebtLater => "Tech debt, planned (resolve later)".to_string(),
        Disposition::BaselineAccepted => {
            "Pre-existing accepted debt (baseline suppression)".to_string()
        }
        Disposition::WaivedInline => "Waived in code (inline camerata:allow)".to_string(),
    }
}

/// Human title for a `matrix_bucket(...)` result (`"do_now"` -> `"First"`, etc.) — shared by
/// `disposition_label` (M7) and anywhere else a bucket needs a reader-facing label. The words are
/// the vocabulary's: the fix order (First, Next, Later), Info and Needs a decision.
pub(crate) fn bucket_title(bucket: &str) -> &'static str {
    use crate::xlsx_export::vocabulary as v;
    match bucket {
        "do_now" => v::FIX_ORDER_FIRST,
        "do_next" => v::FIX_ORDER_NEXT,
        "plan" => v::FIX_ORDER_LATER,
        "informational" => "Info",
        "held" => v::NEEDS_A_DECISION,
        _ => "Accepted",
    }
}

/// Normalize a severity string to Camerata's canonical lowercase vocabulary
/// (`critical`/`high`/`medium`/`low`), defensively, at the read site. A casing drift from an
/// upstream producer (e.g. `"Critical"`) must never silently demote a finding to `low` in the
/// scorecard/matrix — every severity comparison in this module goes through this function
/// exactly once per finding (computed alongside its disposition in `build_report_json`'s
/// partition loop) rather than matching `finding.severity.as_str()` ad hoc in each section.
pub(crate) fn normalize_severity(raw: &str) -> String {
    camerata_rules::severity_bounds::normalize_severity(raw)
}

// The four severity bounds (E2 `max_severity`, W8 `min_severity`, A5.2 `deviation_ceiling`,
// C4-R1 unlocated) and their order live in `camerata_rules::severity_bounds`, shared with the
// `camerata-check` CI gate; the exporters apply them through
// `crate::severity_bounds::bounded_severity`. The three adapters below keep this module's
// unit tests pinned to the same chain, resolving the rule through [`corpus_rule_for`].

#[cfg(test)]
pub(crate) fn clamp_to_rule_max_severity(
    severity: String,
    rule_id: &str,
    corpus: Option<&camerata_rules::RuleSet>,
) -> String {
    camerata_rules::severity_bounds::clamp_to_max_severity(
        severity,
        corpus_rule_for(rule_id, corpus),
    )
}

#[cfg(test)]
pub(crate) fn raise_to_rule_min_severity(
    severity: String,
    f: &Finding,
    corpus: Option<&camerata_rules::RuleSet>,
) -> String {
    camerata_rules::severity_bounds::raise_to_min_severity(
        severity,
        f,
        corpus_rule_for(&f.rule_id, corpus),
    )
}

#[cfg(test)]
pub(crate) fn clamp_deviation_severity(
    severity: String,
    f: &Finding,
    corpus: Option<&camerata_rules::RuleSet>,
) -> String {
    camerata_rules::severity_bounds::clamp_deviation_severity(
        severity,
        f,
        corpus_rule_for(&f.rule_id, corpus),
    )
}

mod citations_fixes;
mod classification;
pub mod counts;
pub(crate) mod counts_prose;
pub(crate) mod dependency_claim;
mod json_types;
mod marking;
pub(crate) mod rule_results;

pub use citations_fixes::*;
pub use classification::*;
pub use counts::{report_counts, ReportCounts, ReviewCounts};
pub use json_types::*;
pub use marking::*;

/// Build the report's single output type from a completed scan + the client's triage
/// dispositions + the (optional, best-effort) rule corpus. **Pure** — no I/O, fully
/// unit-testable.
///
/// # FP exclusion / partitioning (design doc §"FP exclusion in the serializer")
/// Every finding is partitioned by `dispositions.get(finding_key(f))`:
/// - `FalsePositive` -> EXCLUDED from every section (findings, scorecard, matrix,
///   what's-healthy pool), counted ONCE in the methodology line.
/// - `Ignored` -> included in curated findings as "accepted risk" (+ reason); matrix
///   cell `Accepted`.
/// - `TechDebt{Now}` -> matrix cell `Do now`; `TechDebt{Later}` -> matrix cell `Plan`.
/// - `Unresolved` (or absent) -> "Open"; matrix cell from the computed severity×effort
///   quadrant. A draft mid-engagement report (some findings still open) is legitimate —
///   this never blocks the export.
/// - `Finding.status == "suppressed-baseline"` with NO client disposition this session ->
///   pre-existing accepted debt (not a new finding), same matrix treatment as `Ignored`.
///
/// `DEP-AUDIT-1` findings are carved out of the scorecard/matrix/curated-findings
/// entirely — they get their OWN table (§7 `dependency_snapshot`); mixing "your code has a
/// SQL-concat bug" and "your lockfile pins a CVE'd package" into one table would blur two
/// very different remediation types (edit code vs. bump a version).
pub fn build_report_json(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    opts: &ReportOptions,
) -> AuditReportJson {
    let counts = report_counts(reviewed, corpus, opts);
    build_report_json_with_counts(reviewed, corpus, opts, &counts)
}

/// [`build_report_json`] with the package's counts worked out once by the caller
/// (`build_product_package_with_stem`) and passed by reference; they are serialised whole as
/// `counts` beside the old fields.
pub fn build_report_json_with_counts(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    opts: &ReportOptions,
    counts: &ReportCounts,
) -> AuditReportJson {
    // The PDF's data is built from the reviewed report and nothing else (design 3B): the rows
    // with the reviewer's overlay applied, and the reviewer's decisions.
    let report = reviewed.report();
    let dispositions = reviewed.dispositions();
    // Pass-1 W1 seal fix: the evidence-of-violation gate used to run HERE, against a private
    // clone that then shadowed `report` — see `apply_evidence_gate`'s doc comment for the full
    // defect this caused. It now runs upstream, as part of the scan pipeline, strictly before
    // `report` was ever sealed — `report: &SealedReport` above is the compile-time guarantee
    // that it already has.
    // C4-R3: sanitize zero-width/BOM code points out of every finding ONCE, here, before any
    // downstream section touches `path`/`snippet`/`detail`/`captures` — see
    // `sanitize_report_findings`'s doc comment. Shadows the parameter so every other line below
    // (and every other use of `report` in this function) is unchanged.
    let mut report = sanitize_report_findings(report);
    // #1772: the fix of a row answers its heading, on the rows every section below reads.
    heading_fix::answer_the_headings(
        &mut report,
        |f| ruled_out(dispositions, f),
        corpus,
        &opts.chosen_options,
    );
    let report = &report;
    let candidates_reviewed = report.findings.len();

    // Partition: false positives out (counted once), everything else keeps its finding +
    // effective disposition + REASON + normalized severity (S10 — normalized exactly once,
    // here, so no downstream section can silently mis-bucket a `"Critical"`-cased finding as
    // low severity by matching `finding.severity.as_str()` ad hoc).
    let mut excluded_fp = 0usize;
    // P5: `Reviewed` the moment ANY finding carries an explicit THIS-SESSION auditor
    // disposition — see `ReviewState`'s doc comment for why `BaselineAccepted`/`WaivedInline`
    // (sourced from `Finding.status`, not the wire map) never flip this.
    let mut auditor_touched_any_finding = false;
    let mut live: Vec<(&Finding, Disposition, String, String)> = Vec::new();
    for f in &report.findings {
        let wire = dispositions.get(&finding_key(f));
        if let Some(w) = wire {
            if matches!(
                w.state.as_str(),
                "Confirmed" | "Ignored" | "TechDebt" | "FalsePositive"
            ) {
                auditor_touched_any_finding = true;
            }
        }
        if wire.map(|d| d.state.as_str()) == Some("FalsePositive") {
            excluded_fp += 1;
            continue;
        }
        let disposition = classify(f, wire);
        let reason = wire.map(|d| d.reason.clone()).unwrap_or_default();
        // Every severity bound, in one shared definition: normalize, the rule's `min_severity`
        // FLOOR (W8), the C4-R1 null-location safety net, then the `max_severity` and deviation
        // ceilings (E2, A5.2), which get the last word. The live scan and the workbook / CSV /
        // JSON partition call the same function, so no surface can disagree with the PDF; see
        // `severity_bounds`. Applied here once, so every downstream section (matrix bucketing,
        // curated findings, the scorecard) sees the ALREADY-bounded severity and can never
        // independently re-derive the pre-bound one.
        let severity = crate::severity_bounds::bounded_severity(f, corpus);
        live.push((f, disposition, reason, severity));
    }
    let review_state = if auditor_touched_any_finding {
        ReviewState::Reviewed
    } else {
        ReviewState::Raw
    };
    // The repos that flag a credential under the same name, for the display-only note on each
    // such site. Built over the rows the report carries: a row the reviewer dismissed as a false
    // positive is not in the report, so no note may point at it. Nothing to link in one repo.
    let credentials = if report.repos.len() > 1 {
        crate::onboard::credential_cross_ref::CredentialIndex::from_findings(
            live.iter().map(|(f, _, _, _)| *f),
        )
    } else {
        crate::onboard::credential_cross_ref::CredentialIndex::default()
    };

    // Dependency findings get their own §7 lane — carve them out of every other section.
    let (dep_findings, code_findings): (Vec<_>, Vec<_>) = live
        .into_iter()
        .partition(|(f, _, _, _)| f.rule_id == DEP_AUDIT_RULE_ID);

    // ── Matrix + curated findings + scorecard, over code_findings only ───────────
    // C3-6: ONE bucket computation per finding (`effective_bucket`, which now folds in the
    // informational/uncited-AI gates below `matrix_bucket` always needed a caller to apply
    // separately) — buffered per bucket with an explicit (severity, provenance tier, location)
    // sort key rather than pushed straight into `matrix` in iteration order. Ordering within a
    // bucket is now a real signal (a security-floor medium must rank ahead of an architecture/
    // advisory medium of the same severity), so it can no longer be left to insertion order.
    // The Fix each row's sub-group is in, for the top three: three DISTINCT Fixes, not three rows.
    let fix_index = crate::review_tree::FixIndex::new(report.tree.as_ref(), &report.findings);
    #[allow(clippy::type_complexity)]
    let mut bucketed: HashMap<
        &'static str,
        Vec<((u8, u8, String, String, usize), FindingRefJson)>,
    > = HashMap::new();
    for (f, disposition, _, severity) in &code_findings {
        // Bug 4: convention-to-consider rows are diverted to the informational appendix BEFORE
        // the severity×effort quadrant — they must never reach do_now/do_next/plan. The
        // invariant that a critical/high is never informational lives in `is_informational`.
        // P3: an AI-tier finding with no grounded citation (`is_uncited_ai_finding`) is ALSO
        // routed here — deliberately independent of severity (see that function's doc
        // comment), since the whole point is to catch the critical/high findings that would
        // otherwise sit in the curated set carrying "AI-advisory, model-inferred." C5-8 adds a
        // THIRD such signal (an action-tier row with no fix to show at all). All three gates
        // now live INSIDE `effective_bucket` itself (C3-6) — kept as separate bools here only
        // because the appendix headline below needs to say WHICH reason applied.
        // `chosen_option_for_rule` is needed by `effective_bucket`'s C5-8 "has a fix" check
        // below, so it is computed here, ahead of that call, rather than after it as before.
        let chosen_option_for_rule =
            crate::run_options::of(&opts.chosen_options, &f.repo, &f.rule_id);
        let gate_uncited = is_uncited_ai_finding(f, corpus);
        let gate_no_fix = is_action_row_missing_a_fix_with(
            f,
            *disposition,
            severity,
            corpus,
            report.test_file_count,
            chosen_option_for_rule,
            &opts.chosen_options,
        );
        // C6-B4: computed independently (same pattern as `gate_no_fix` just above) purely so
        // the headline below can say WHICH held-for-review reason applied — `effective_bucket`
        // checks `is_action_row_missing_a_fix` FIRST, so when both this and `gate_no_fix` are
        // true the fix-missing reason wins in the headline below, matching the bucket the two
        // gates agree on either way (both route to "held").
        let gate_no_estimate = is_action_row_missing_an_estimate(
            f,
            *disposition,
            severity,
            corpus,
            report.test_file_count,
            chosen_option_for_rule,
        );
        let bucket = effective_bucket_with(
            f,
            *disposition,
            severity,
            corpus,
            report.test_file_count,
            chosen_option_for_rule,
            &opts.chosen_options,
        );
        // C4-P2: `title_for_finding` (not a bare corpus-or-rule_id join) so an AI-tier finding
        // grounded via the P3 class fallback gets a human-readable title too, instead of a
        // header that is nothing but the model's own invented rule id repeated.
        let fallback_title = title_for_finding(f, corpus);
        // P4: a deterministic floor finding renders its AUTHORED, repo-specific headline
        // (never the gate's raw "Deny…" directive) when the corpus has one for this rule;
        // an AI-tier / not-yet-authored finding falls back to the pre-P4 derivation exactly
        // as before. See `client_headline_and_detail`'s doc comment.
        let (base_headline, _) =
            client_headline_and_detail(f, corpus, &fallback_title, chosen_option_for_rule);
        // P3 / C5-8 / C6-B4: an honest "why is this not curated" marker for the appendix row,
        // distinct from the other informational/held reasons (which the appendix count
        // doesn't otherwise distinguish either — see `matrix.informational`'s doc comment).
        // `gate_uncited` is mutually exclusive with the other two by construction
        // (`effective_bucket` checks `is_uncited_ai_finding` before ever reaching either
        // fix/estimate-availability check); `gate_no_fix` and `gate_no_estimate` can both be
        // true for the same row (no fix usually means no estimate either), so `gate_no_fix`'s
        // arm is checked first and wins the headline in that case — not an ordering ambiguity,
        // just a priority pick between two reasons that both land the SAME row in "held".
        // A row held for a reviewer keeps a plain headline. The concrete reason it is waiting is
        // its own field (`why_waiting`), never a prefix on the headline: "Needs review (uncited
        // ...)" is the engine talking to itself.
        let headline = base_headline;
        // C6-B4 (amended): a missing estimate NO LONGER routes a row to held, so the reason only
        // applies when the row genuinely IS out of the action tier for some other reason. A
        // curated action row that merely lacks an effort band keeps no reason and renders an
        // honest "not estimated this run" in its effort field instead.
        let why_waiting = waiting_reason(
            gate_uncited,
            gate_no_fix,
            gate_no_estimate && (bucket == "held" || bucket == "informational"),
        );
        // C3-6 item 3: provenance tier for the within-bucket sort, via `citation_for_finding`
        // (not the plain `resolve_citation`) so an AI-tier finding upgraded to a grounded class
        // (P3) sorts by the SAME resolved citation the curated-findings section shows for it.
        let provenance_rank = provenance_tier_rank(&citation_for_finding(f, corpus).kind);
        let sort_key = (
            severity_rank(severity),
            provenance_rank,
            f.repo.clone(),
            f.path.clone(),
            f.line,
        );
        let mut reference = finding_ref(
            f,
            severity,
            headline,
            bucket,
            corpus,
            chosen_option_for_rule,
        );
        reference.why_waiting = why_waiting.map(str::to_string);
        reference.fix_id = fix_index.fix_id_of(f);
        bucketed
            .entry(bucket)
            .or_default()
            .push((sort_key, reference));
    }
    let mut matrix = MatrixJson::default();
    for (key, target) in [
        ("do_now", &mut matrix.do_now),
        ("do_next", &mut matrix.do_next),
        ("plan", &mut matrix.plan),
        ("accepted", &mut matrix.accepted),
        ("informational", &mut matrix.informational),
        ("held", &mut matrix.held),
    ] {
        if let Some(mut entries) = bucketed.remove(key) {
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            *target = entries.into_iter().map(|(_, e)| e).collect();
        }
    }

    // ── W1: report-build-time ledger stage ────────────────────────────────────────
    // `has_rule_ledger_data` gates every ledger-derived section below on whether `report`
    // actually carries real per-rule facts (the live pipeline always populates these via
    // `onboard::audit_repos`) — a report built before W1, or a test fixture that never
    // touches `report.ledger`, falls back to the pre-W1 derivation so existing behavior is
    // unchanged. `report_ledger` is a CLONE (this function stays pure/no-mutation of
    // `report`) that additionally records THIS function's own row-accounting: every
    // `code_finding` is either curated (do_now/do_next/plan/accepted), held, informational,
    // excluded as a false positive, or carved into the dependency snapshot — see
    // `StageAccounting::other` for the last two, which don't fit the four named buckets.
    let has_rule_ledger_data = report.ledger.rules().next().is_some();
    let mut report_ledger = report.ledger.clone();
    {
        let rows_in = candidates_reviewed;
        let rows_out =
            matrix.do_now.len() + matrix.do_next.len() + matrix.plan.len() + matrix.accepted.len();
        let mut acc = crate::scan_ledger::StageAccounting {
            routed_held: matrix.held.len(),
            routed_informational: matrix.informational.len(),
            ..Default::default()
        };
        acc.other
            .push(("excluded_false_positive".to_string(), excluded_fp));
        acc.other.push((
            "dependency_snapshot_carve_out".to_string(),
            dep_findings.len(),
        ));
        report_ledger.record_stage("report-build-partition", rows_in, rows_out, acc);
    }

    // Curated findings: grouped by rule (sorted for deterministic output), each rule's
    // sites sorted by repo/path/line.
    #[allow(clippy::type_complexity)]
    let mut by_rule: std::collections::BTreeMap<
        String,
        Vec<(&Finding, Disposition, String, String)>,
    > = std::collections::BTreeMap::new();
    // C6-B1 (closes a client-facing "counted but never rendered" bug): this loop used to
    // `continue` past an `is_uncited_ai_finding` row entirely — the stale reasoning (see the
    // removed comment, and `uncited_ai_row_provenance_and_citation_are_never_borrowed_from_a_
    // sibling`'s now-outdated doc comment) was "it was already routed to `matrix.informational`
    // above, so no `CuratedGroupJson` is needed for it." That was true ONLY of the gate's
    // original, pre-C5-7 shape, where an uncited AI finding always landed in `informational`.
    // C5-7 (see `effective_bucket`'s doc comment) now routes a high/critical uncited finding to
    // `"held"` instead — a severity-unbounded bucket the "Held for review" PDF section (and the
    // cover/scorecard/xlsx counts, all of which tally `code_findings` directly) already expect
    // to see rendered. Skipping the row here left it counted in `matrix.held`, the cover severity
    // strip, the category scorecard and `json/inspection.json`/the workbook, while the PDF renderer
    // never emitted it anywhere — not the matrix (expected: held is out of scope for the
    // severity x effort grid), not curated (expected: this gate's whole point), and NOT Held for
    // review either, because no site ever existed for it to render. Every `code_findings` row
    // now unconditionally gets a `CuratedSiteJson` here; the uncited-AI gate still keeps it OUT
    // of `curated_findings` — the actual client-facing guarantee — via the bucket-based
    // `curated_findings` / `held_for_review_findings` partition below (its `bucket` field is
    // already `"informational"` or `"held"`, never an action tier, for exactly this finding; see
    // `effective_bucket`), not by erasing the row from existence.
    for (f, disposition, reason, severity) in &code_findings {
        by_rule.entry(f.rule_id.clone()).or_default().push((
            f,
            *disposition,
            reason.clone(),
            severity.clone(),
        ));
    }
    let mut all_curated_groups: Vec<CuratedGroupJson> = Vec::new();
    for (rule_id, mut sites) in by_rule {
        sites.sort_by(|a, b| {
            (&a.0.repo, &a.0.path, a.0.line).cmp(&(&b.0.repo, &b.0.path, b.0.line))
        });
        // `sites` is only ever populated via `.or_default().push(...)` above — a `rule_id` key
        // only exists in `by_rule` because at least one finding was pushed under it, so the
        // group is non-empty by construction.
        let first_site = sites
            .first()
            .expect("a curated-findings group is only built from a non-empty site list")
            .0;
        // C4-P2: the group header's citation/title render next to `sites[0]` specifically (see
        // the template's `render_site(group.sites.at(0), after_headline: [...group.citation...])`)
        // — so they must be THAT SITE's own resolved values, never independently re-derived
        // from the bare `rule_id` or picked from whichever OTHER member of the group happens to
        // classify into a grounded citation first. Every site in `sites` already passed the P3
        // citation gate (not AI-tier, or AI-tier and grounded — see the `continue` above), so
        // `first_site`'s own citation is always already non-advisory (or, for a non-AI-tier
        // group, identical across every member since it depends only on the shared `rule_id`)
        // — this is never a downgrade from the prior "first non-advisory across all members"
        // derivation, just the same answer computed without a cross-member search that could
        // silently diverge from `sites[0]` if a future change weakened the gate above.
        let citation = citation_for_finding(first_site, corpus);
        let title = title_for_finding(first_site, corpus);
        let site_jsons: Vec<CuratedSiteJson> = sites
            .iter()
            .map(|(f, disposition, reason, severity)| {
                // `chosen_option_for_rule` feeds `effective_bucket`'s C5-8 "has a fix" check
                // below, so (same reordering as the matrix-building loop above) it is computed
                // ahead of that call now, not after it.
                let chosen_option_for_rule =
                    crate::run_options::of(&opts.chosen_options, &f.repo, &rule_id);
                // Bug 4 / C3-6: keep the curated-site LABEL in lockstep with the matrix cell
                // this finding actually lands in — an informational row reads "Convention to
                // consider", never "Open (recommended: Later)". `effective_bucket` is the SAME
                // call the matrix-building pass above makes for this finding, so the two can
                // never compute a different answer for the same row.
                let bucket = effective_bucket_with(
                    f,
                    *disposition,
                    severity,
                    corpus,
                    report.test_file_count,
                    chosen_option_for_rule,
                    &opts.chosen_options,
                );
                // C5-8: a no-fix-held row still appears here — same rule, same group, just this
                // one site's `bucket` is `"held"` instead of an action tier. Disclose WHY in its
                // own headline too, not only via `disposition_label`'s generic held-for-review
                // wording, so a reader scanning this site within its rule's curated group sees
                // the concrete reason right next to it.
                let gate_no_fix = is_action_row_missing_a_fix_with(
                    f,
                    *disposition,
                    severity,
                    corpus,
                    report.test_file_count,
                    chosen_option_for_rule,
                    &opts.chosen_options,
                );
                // C6-B4: same disclosure pattern as `gate_no_fix` just above — see that gate's
                // sibling-ordering note in the matrix-bucketing loop for why `gate_no_fix` wins
                // the headline when both are true for the same row.
                let gate_no_estimate = is_action_row_missing_an_estimate(
                    f,
                    *disposition,
                    severity,
                    corpus,
                    report.test_file_count,
                    chosen_option_for_rule,
                );
                // C6-B1: same disclosure for the uncited-AI gate, now that this loop no longer
                // `continue`s past such a finding (see the `by_rule`-population loop above) —
                // mirrors the identical `gate_uncited` headline prefix the matrix-bucketing loop
                // computes for the same row, so the wording is identical wherever the row renders.
                let gate_uncited = is_uncited_ai_finding(f, corpus);
                let confirmed_by_client = dispositions
                    .get(&finding_key(f))
                    .map(|d| d.confirmed_by_client)
                    .unwrap_or(false);
                // P4: prefer the authored, repo-specific (headline, detail) pair over the raw
                // gate text — see `client_headline_and_detail`'s doc comment. `detail` here is
                // NOT `f.detail.clone()` unconditionally anymore: for a floor finding with an
                // authored template, it's the authored client-facing detail instead of the
                // gate's own "Deny…" enforcement prose.
                let (base_headline, detail) =
                    client_headline_and_detail(f, corpus, &title, chosen_option_for_rule);
                // The headline stays plain; the reason a row is waiting is `why_waiting`.
                let headline = base_headline;
                let why_waiting = waiting_reason(
                    gate_uncited,
                    gate_no_fix,
                    gate_no_estimate && (bucket == "held" || bucket == "informational"),
                );
                let specific_fix = f
                    .fix_specific
                    .as_deref()
                    .map(fix_text::prepare)
                    .filter(|s| !s.is_empty());
                CuratedSiteJson {
                    repo: f.repo.clone(),
                    path: f.path.clone(),
                    line: f.line,
                    snippet: cap_snippet(&f.snippet),
                    detail,
                    severity: severity.clone(),
                    // C4-P3: calibration's own effort, else the rule's authored effort band —
                    // see `resolve_effort`'s doc comment. Never `f.effort.clone()` alone: that
                    // left every architectural/RLS-replay floor finding (no calibration, no
                    // per-finding default) rendering "not estimated this run" even when the
                    // rule itself carries a defensible authored band.
                    effort: resolve_effort(f, &rule_id, corpus, chosen_option_for_rule),
                    // C4-P2: the canonical reconciled confidence (see `hedge_confidence`'s doc
                    // comment) — never the raw `f.confidence` alone, so a row the matrix pass
                    // above bucketed "informational" for a NON-confidence reason (an
                    // `info`-severity note, a testing-style deviation, an absence-type stance
                    // rule) still shows `"needs-review"` here, matching the narrative's own
                    // "held for a human reviewer's judgment call" framing instead of printing
                    // "high"/blank next to a row that is, by construction, not curated.
                    confidence: hedge_confidence(f, bucket),
                    disposition: row_disposition_label(
                        f,
                        *disposition,
                        reason,
                        bucket,
                        confirmed_by_client,
                    ),
                    bucket: bucket.to_string(),
                    also_matches: f.also_matches.clone(),
                    also_matches_titles: also_matches_titles(&f.also_matches, corpus),
                    // C4-P2: this SITE's own resolved citation — never the group's (which
                    // renders once, next to `sites[0]`, in the template) — so a consumer that
                    // wants the per-finding citation (the cross-artifact equality gate, a future
                    // template revision) never has to assume group membership implies an
                    // identical citation for every site.
                    citation: citation_for_finding(f, corpus),
                    headline,
                    why_waiting: why_waiting.map(str::to_string),
                    // P2: `f.fix_specific` was generated at SCAN time by
                    // `ai_audit::generate_fix_specifics` (this layer stays pure/synchronous —
                    // no model access here, just a read) — a codebase-specific fix that the
                    // template renders ABOVE `fix` (the rule's generic remediation is now
                    // secondary context only). `None` when generation never ran (a
                    // deterministic-only scan) or gave up after retries — in the latter case
                    // `fix` (resolved just above from the rule's own authored remediation)
                    // still renders as the primary "Fix:" line (C3-1b: a pipeline failure here
                    // never removes the finding's fix, only its codebase-specific flavor).
                    //
                    // C6-B3: a give-up no longer always leaves `fix_specific` (and therefore
                    // `fix_for_this_finding`) at `None` — `generate_fix_specifics` now
                    // instantiates the rule's OWN authored remediation against this finding's
                    // own identifiers and writes THAT into `fix_specific`, via the exact same
                    // `resolve_fix` machinery this `fix` field below calls. When it does, the
                    // two fields would otherwise render the IDENTICAL sentence twice (a bold
                    // "Fix:" line immediately followed by a "General guidance:" line repeating
                    // it verbatim) — `fix` is suppressed here whenever it's byte-identical to
                    // `fix_for_this_finding`, so the template's secondary line only ever adds
                    // information, never echoes the primary line back.
                    fix: {
                        let generic = resolve_fix_for_row_chosen(
                            &rule_id,
                            corpus,
                            f,
                            chosen_option_for_rule,
                            &opts.chosen_options,
                        );
                        if generic == specific_fix {
                            None
                        } else {
                            generic
                        }
                    },
                    // D8: the label beside the fix, from the same two facts the fields above
                    // were built from (the specific fix and the rule's own authored one).
                    fix_type: {
                        let authored = resolve_fix_for_row_chosen(
                            &rule_id,
                            corpus,
                            f,
                            chosen_option_for_rule,
                            &opts.chosen_options,
                        );
                        fix_type_label(
                            f,
                            specific_fix.is_some(),
                            authored.is_some(),
                            specific_fix.is_some() && authored == specific_fix,
                        )
                        .to_string()
                    },
                    // The model's text gets the same wrap-joining as the authored text, so the
                    // equality above compares like with like.
                    fix_for_this_finding: specific_fix,
                    // W7 (C5): the absorbed sites, verbatim — see the field's doc comment.
                    also_locations: f.also_locations.clone(),
                    also_sites: also_sites_for(f, corpus),
                    also_flagged_here: also_flagged_here_for(f, corpus),
                    same_credential_note: crate::onboard::credential_cross_ref::note(
                        &credentials.also_flagged_in(f),
                    ),
                    compared_with: f.compared_with.clone(),
                    severity_adjustments: crate::severity_bounds::severity_adjustment_lines(
                        f, corpus,
                    ),
                    site_count: f.places().len(),
                    reviewer_edited: overlay::is_reviewer_edited(f),
                    edit_ids: overlay::edit_ids_of(f),
                    kind: camerata_api_types::audit::KindOnWire(f.kind.clone()),
                }
            })
            .collect();
        let repos = if report.repos.len() > 1 {
            let mut repos: Vec<String> = site_jsons.iter().map(|s| s.repo.clone()).collect();
            repos.sort();
            repos.dedup();
            repos
        } else {
            Vec::new()
        };
        all_curated_groups.push(CuratedGroupJson {
            rule_id,
            title,
            citation,
            sites: site_jsons,
            repos,
        });
    }

    // C4-P4 (residual defect 5) / C5-4: split fully-informational-or-held groups into their own
    // section, then order the remaining (genuinely curated) groups by severity desc / bucket /
    // confidence — see `AuditReportJson::curated_findings`'s and `::held_for_review_findings`'s
    // doc comments for the eligibility rule and `curated_group_sort_key` for the ordering
    // itself. `"held"` (C5-4) is treated identically to `"informational"` here: a group whose
    // every site is either appendix-worthy or calibration-hedged (at ANY severity) is never
    // curated, and a high/critical hedge must land in `held_for_review_findings`, not
    // `curated_findings` — that is the whole point of the C5-4 fix.
    let (mut curated_findings, mut held_for_review_findings): (
        Vec<CuratedGroupJson>,
        Vec<CuratedGroupJson>,
    ) = all_curated_groups.into_iter().partition(|g| {
        g.sites
            .iter()
            .any(|s| !matches!(s.bucket.as_str(), "informational" | "held"))
    });
    curated_findings.sort_by_key(curated_group_sort_key);
    held_for_review_findings.sort_by_key(curated_group_sort_key);

    // Scorecard: group by category, over code_findings (all of them, so an accepted
    // high-severity item still shows up in the severity counts — only the STATUS chip
    // ignores accepted/baseline risk, so "Action-needed" means genuinely open exposure).
    #[allow(clippy::type_complexity)]
    let mut by_category: std::collections::BTreeMap<
        String,
        Vec<&(&Finding, Disposition, String, String)>,
    > = std::collections::BTreeMap::new();
    for entry in &code_findings {
        // C4-P2: `category_for_finding` (not the bare rule-id `category_for`) so an AI-tier
        // finding with no corpus entry groups under its real semantic category (e.g.
        // "Rls Policy") instead of a mangled rule-id-derived key — see that function's doc
        // comment for the "0 rules checked" bug this closes.
        by_category
            .entry(category_for_finding(entry.0, corpus))
            .or_default()
            .push(entry);
    }
    // A category audited this run but with ZERO real findings must still get a scorecard
    // row (status "Clean", audited_rules > 0, clean_rules == audited_rules) — otherwise a
    // fully clean category is silently invisible in the scorecard instead of visibly
    // reading "Clean", and the nice-to-have Action-needed -> Attention -> Clean ordering has
    // no Clean rows to place.
    for rid in &report.provenance.audited_rule_ids {
        by_category.entry(category_for(rid, corpus)).or_default();
    }
    // C5-1 (coverage accounting): a rule counts as "matched this run" if it fired as a PRIMARY
    // (`f.rule_id`) OR survived only as a merged `also_matches` member — a rule demoted into
    // `also_matches` by `ai_audit::merge_location_group`/`merge_semantic_group` genuinely fired;
    // it just lost the primary slot to another finding describing the same defect. Before this,
    // `rule_ids_with_findings`/`rule_ids_with_any_finding` below only ever looked at the
    // PRIMARY's own `rule_id`, so an absorbed rule — most commonly the deterministic rule a
    // pre-fix merge used to demote behind an inflated AI primary (see `merge_semantic_group`'s
    // `primary_rank` doc comment) — showed 0 findings in the Coverage sheet and was listed as
    // "verified clean" even though it fired and was merged into a visible row. Keyed by each
    // absorbed id's OWN category (via `category_for`, the same join `audited_rule_ids` uses just
    // above) since an absorbed AI/adopted id can belong to a different category than the
    // primary's — a member matched under ITS category, not necessarily the row's displayed one.
    let mut matched_rule_ids_by_category: std::collections::BTreeMap<
        String,
        std::collections::HashSet<String>,
    > = std::collections::BTreeMap::new();
    // A made-up id merged into another row counts under the library rule it was fitted to
    // (#742), as its own rows do.
    let fits = crate::rule_fit::fits_of(report.ledger.rule_fit());
    let counted = |id: &str| -> String { fits.get(id).map_or(id, |lib| *lib).to_string() };
    for (f, _, _, _) in &code_findings {
        let rule = crate::rule_fit::grouping_rule_id(f);
        matched_rule_ids_by_category
            .entry(category_for_finding(f, corpus))
            .or_default()
            .insert(rule.to_string());
        // A library rule with a finding is counted in the rule's OWN area too, so its clean count
        // there never says clean while Rules checked says it found a place. A fitted row already
        // lives in that area (#742); a row whose category a reviewer edited lives in the edited
        // area, and its rule is still found in its own (#742).
        if corpus.is_some_and(|c| c.get_by_id(rule).is_some()) {
            matched_rule_ids_by_category
                .entry(category_for(rule, corpus))
                .or_default()
                .insert(rule.to_string());
        }
        for also_id in &f.also_matches {
            let also_id = counted(also_id);
            matched_rule_ids_by_category
                .entry(category_for(&also_id, corpus))
                .or_default()
                .insert(also_id);
        }
        // H6: a rule that survived only as an absorbed site (`also_locations`) fired just as
        // genuinely as one demoted into `also_matches`; counting it clean in its own category
        // was the same false statement one channel over.
        for site in &f.also_locations {
            let site_rule = counted(&site.rule_id);
            matched_rule_ids_by_category
                .entry(category_for(&site_rule, corpus))
                .or_default()
                .insert(site_rule);
        }
    }
    // The Fixes, the escalated places, the conventions and the problems by area of the reviewed
    // report, worked out once from one partition of its rows. The scorecard and the cover count
    // problems (one for each place) from it, the way the workbook's scorecard does.
    let crate::xlsx_export::PdfSections {
        escalated: escalated_items,
        patterns: sub_group_patterns,
        tasks: task_lines,
        dependency_upgrades,
        fixes: fix_facts,
        conventions,
        problem_counts,
    } = crate::xlsx_export::pdf_sections(reviewed, corpus, &opts.chosen_options);
    // What the ledger says of each selected rule: selection alone is never "checked".
    use rule_results::RuleResult;
    let outcomes = reviewed.rule_outcomes();
    // The area of a rule the engine always runs is listed too when that rule was not checked.
    for (rid, _) in outcomes.unselected_gaps() {
        by_category.entry(category_for(rid, corpus)).or_default();
    }
    let mut scorecard_rows: Vec<CategoryRowJson> = Vec::new();
    for (category, entries) in &by_category {
        let [critical, high, medium, low] = problem_counts.get(category).copied().unwrap_or([0; 4]);
        let mut open_high_or_critical = false;
        let mut open_lesser = false;
        let mut rule_ids_with_findings: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        for entry in entries.iter() {
            let f = entry.0;
            let disposition = entry.1;
            let severity = entry.3.as_str();
            rule_ids_with_findings.insert(crate::rule_fit::grouping_rule_id(f).to_string());
            // `Confirmed` is still open: the auditor has established that the finding is real,
            // which is the opposite of it having been dealt with. Omitting it here would let a
            // fully-reviewed scan of real criticals report its category as "Clean".
            let still_open = matches!(
                disposition,
                Disposition::Unresolved
                    | Disposition::Confirmed
                    | Disposition::TechDebtNow
                    | Disposition::TechDebtLater
            );
            if still_open {
                match severity {
                    "critical" | "high" => open_high_or_critical = true,
                    _ => open_lesser = true,
                }
            }
        }
        // C5-1: fold in every rule id absorbed into THIS category via `also_matches` (see the
        // doc comment on `matched_rule_ids_by_category` above) — a rule that only survived as a
        // merged member still genuinely matched and must count toward `audited_rules`/never
        // toward `clean_rules`.
        if let Some(absorbed) = matched_rule_ids_by_category.get(category) {
            rule_ids_with_findings.extend(absorbed.iter().cloned());
        }
        let audited_in_category: Vec<&str> = report
            .provenance
            .audited_rule_ids
            .iter()
            .map(String::as_str)
            .filter(|rid| category_for(rid, corpus) == *category)
            .collect();
        // Each selected rule counts by what the ledger says of it. A row under the rule (a
        // convention, or a problem a reviewer moved to another area) keeps it from reading clean
        // here. A report with no ledger has only its findings to go by.
        let tally = rule_results::ResultTally::of(audited_in_category.iter().map(|rid| {
            let has_row = rule_ids_with_findings.contains(*rid);
            match outcomes.get(rid).map(|o| (o.result, o.gap)) {
                Some((RuleResult::Clean, gap)) if has_row => (RuleResult::NotShownClean, gap),
                None if has_row => (RuleResult::NotShownClean, false),
                Some(outcome) => outcome,
                None => (RuleResult::Clean, false),
            }
        }))
        .with_unselected_gaps(
            outcomes
                .unselected_gaps()
                .filter(|(rid, _)| category_for(rid, corpus) == *category)
                .map(|(_, result)| result),
        );
        let nothing_found = critical + high + medium + low == 0;
        // C4-P2: "rules checked" for this category is the selected rules the ledger shows as
        // checked, plus every DISTINCT other rule id that fired a finding here. An AI-tier
        // finding's invented rule id is never in `provenance.audited_rule_ids` (the AI tier
        // doesn't pre-declare which ids it might invent), so without this a category whose
        // only findings are AI-tier reads "0 rules checked" next to a nonzero finding count:
        // you cannot find a violation of a rule you never checked. "Clean" is said of a
        // selected rule only, which an ad hoc id can never be.
        let audited_rules = tally.checked
            + rule_ids_with_findings
                .iter()
                .filter(|rid| !audited_in_category.contains(&rid.as_str()))
                .count();
        let clean_rules = tally.clean;
        let status = if nothing_found && audited_rules == 0 {
            // Not one rule of the area was checked in full, so nothing is known to be clean.
            if tally.partly > 0 {
                "Partly checked"
            } else if tally.with_gap > 0 {
                "Not checked"
            } else {
                "Nothing to check"
            }
        } else if nothing_found && tally.with_gap > 0 {
            "Partly checked"
        } else if nothing_found {
            // No problem in this area: it is never marked for action.
            "Clean"
        } else if open_high_or_critical {
            "Action-needed"
        } else if open_lesser {
            // Medium or low: an area with a problem still open is never clean.
            "Attention"
        } else if tally.with_gap > 0 {
            // Every problem in it is accepted and there may be more.
            "Partly checked"
        } else {
            // Every problem in it is accepted.
            "Clean"
        };
        scorecard_rows.push(CategoryRowJson {
            category: category.clone(),
            critical,
            high,
            medium,
            low,
            status: status.to_string(),
            audited_rules,
            clean_rules,
            rules_with_gap: tally.with_gap,
            rules_nothing_to_check: tally.nothing_to_check,
            rules_line: rule_results::scorecard_rules_line(audited_rules, clean_rules, tally),
        });
    }
    // Nice-to-have: Action-needed -> Attention -> Clean, not BTreeMap-alphabetical — the
    // categories that most need a reader's attention lead the table.
    scorecard_rows.sort_by(|a, b| {
        fn rank(status: &str) -> u8 {
            match status {
                "Action-needed" => 0,
                "Attention" => 1,
                "Not checked" | "Partly checked" => 2,
                _ => 3,
            }
        }
        (rank(&a.status), &a.category).cmp(&(rank(&b.status), &b.category))
    });

    // ── What's healthy: audited rules with ZERO real (non-FP) findings ───────────
    // Capped (S6) at grounded-citation rules first, then whatever else fits, so a large
    // corpus doesn't turn this section into dozens of bullets that read as padding; the
    // remainder is summarized in one honest count line instead of silently dropped.
    const WHATS_HEALTHY_CAP: usize = PDF_MAX_HEALTHY_RULES;
    // C5-1: a rule that only survived a merge as an absorbed `also_matches` member (never its
    // own primary row) still genuinely fired this run — see `matched_rule_ids_by_category`'s doc
    // comment above for the full "0 in Coverage, listed as verified clean" bug this closes.
    // "Healthy" is global (not per-category, unlike the scorecard above), so this folds every
    // `also_matches` id in directly rather than going through the per-category map.
    //
    // W23 (2026-10-20): `also_locations` is folded in for the SAME reason, and its omission
    // was the C5-1 defect one channel over. `also_matches` carries a same-location demotion
    // (a rule id set); `also_locations` carries a MERGE ABSORPTION (one entry per absorbed
    // finding, each with its own originating `rule_id`). A rule that survived only as an
    // absorbed location fired just as genuinely as one that survived as a demotion, and
    // listing it clean is the same false statement.
    //
    // Measured on the 2026-10-18 hearth export: SEC-NO-SECRET-FILE-1 (a committed
    // `.env.production`, CRITICAL) had two `also_locations` entries and no direct row, and
    // ARCH-OBSERVABILITY-SILENT-FAILURE-1 one. Both were eligible for "What's healthy" — the
    // report would have told the client their committed secret belonged to a verified-clean
    // rule.
    let rule_ids_with_any_finding: std::collections::HashSet<String> = code_findings
        .iter()
        .flat_map(|(f, _, _, _)| {
            // A made-up id merged into the row counts under the rule it was fitted to (#742).
            std::iter::once(crate::rule_fit::grouping_rule_id(f).to_string())
                .chain(f.also_matches.iter().map(|id| counted(id)))
                .chain(f.also_locations.iter().map(|l| counted(&l.rule_id)))
                // A source collapsed into the row fired under its own rule at this place, and a
                // row the review tree files under a rule's node is a problem in that rule's
                // family (a tool's row the mapping assigns to the native rule): neither rule
                // is clean.
                .chain(f.flagged_by.iter().map(|b| counted(&b.rule_id)))
                .chain(
                    f.group_path
                        .get(1)
                        .and_then(|node| node.strip_prefix("rule:"))
                        .map(str::to_string),
                )
        })
        .collect();
    // W1: "verified clean" is sourced from the LEDGER (`ran && findings_emitted == 0`) when
    // the scan populated one — a rule the ledger knows did NOT run (e.g. the item-4 defect:
    // declares mechanical enforcement with no wired detector) can never appear here just
    // because it was merely SELECTED. `report.provenance.audited_rule_ids` (every selected
    // rule, regardless of execution) remains the fallback for a report with no ledger data
    // (pre-W1 persisted reports, or a test fixture that never populates `report.ledger`), so
    // existing behavior is unchanged there.
    let healthy_candidate_ids: Vec<String> = if has_rule_ledger_data {
        report_ledger.healthy_rule_ids()
    } else {
        report.provenance.audited_rule_ids.clone()
    };
    let several_services = has_rule_ledger_data && report.repos.len() > 1;
    let mut healthy_rules: Vec<HealthyRuleJson> = healthy_candidate_ids
        .iter()
        .filter(|rid| !rule_ids_with_any_finding.contains(rid.as_str()))
        // The scorecard and Rules checked read the same result: a rule they do not call clean
        // (nothing in its scope here, a row that carries it) is not healthy either. With several
        // services the per-service cells below decide.
        .filter(|rid| {
            outcomes
                .get(rid)
                .is_none_or(|o| !o.gap && (several_services || o.result == RuleResult::Clean))
        })
        .filter_map(|rid| {
            let services = |holds: fn(&crate::scan_ledger::CellState) -> bool| -> Vec<String> {
                outcomes
                    .get(rid)
                    .filter(|_| several_services)
                    .into_iter()
                    .flat_map(|o| &o.by_repo)
                    .filter(|r| holds(&r.state))
                    .map(|r| r.repo.clone())
                    .collect()
            };
            let clean_in = services(|s| *s == crate::scan_ledger::CellState::Clean);
            let not_applicable_in =
                services(|s| matches!(s, crate::scan_ledger::CellState::NotApplicable { .. }));
            // With several services, a rule that is clean in none of them is not healthy: the
            // list would name it without saying where it was checked and found clean.
            if several_services && clean_in.is_empty() {
                return None;
            }
            Some(HealthyRuleJson {
                rule_id: rid.clone(),
                title: corpus
                    .and_then(|c| c.get_by_id(rid))
                    .map(|r| r.title.clone())
                    .unwrap_or_else(|| crate::client_text::plain_rule_name(rid)),
                citation: resolve_citation(rid, None, corpus),
                clean_in,
                not_applicable_in,
            })
        })
        .collect();
    healthy_rules.sort_by(|a, b| {
        let grounded_first = |kind: &str| if kind == "grounded" { 0 } else { 1 };
        (grounded_first(&a.citation.kind), &a.rule_id)
            .cmp(&(grounded_first(&b.citation.kind), &b.rule_id))
    });
    let further_clean_count = healthy_rules.len().saturating_sub(WHATS_HEALTHY_CAP);
    healthy_rules.truncate(WHATS_HEALTHY_CAP);

    // ── W1: "excluded from this audit" — rules the ledger confirms did NOT run ───
    // Only ever populated from the ledger. There is no pre-W1 fallback source for this
    // section, and in particular `ScanReport::excluded_mechanical_rules` is NOT one: it is a
    // different, older field that is now VESTIGIAL. `split_scannable_rules_from` has returned
    // a hard-coded `Vec::new()` for it since W4 dropped CI-tier exclusion from the semantic
    // pass ("Every selected rule reaches the semantic pass now — no CI-tier exclusion"), so
    // nothing populates it and its two remaining readers — the cockpit scan header and
    // `xlsx_export::write_coverage_sheet`'s "Excluded from this code-only audit" block — can
    // only ever render empty. Left in place rather than removed: it is persisted on
    // `ScanReport`, and a pre-W4 report loaded from disk could still carry real content.
    // The same list, in the same order, as the rule rows of the workbook's Not checked sheet.
    let rules_not_run: Vec<ExcludedRuleJson> = outcomes
        .listed()
        .iter()
        .map(|gap| ExcludedRuleJson {
            rule_id: gap.rule_id.clone(),
            title: corpus
                .and_then(|c| c.get_by_id(&gap.rule_id))
                .map(|r| r.title.clone())
                .unwrap_or_else(|| gap.rule_id.clone()),
            reason: gap.reason.clone(),
        })
        .collect();

    // ── §7 Dependency snapshot ─────────────────────────────────────────────────
    let dep_rows: Vec<DependencyFindingJson> = dep_findings
        .iter()
        .map(|(f, _, _, severity)| DependencyFindingJson {
            package: f.snippet.clone(),
            advisory: f.detail.clone(),
            severity: severity.clone(),
            repo: f.repo.clone(),
            decision: advisory_decision(f, dispositions.get(&finding_key(f)))
                .map(|(_, label)| label)
                .unwrap_or_default(),
        })
        .collect();
    let dep_coverage_notes: Vec<String> = report
        .coverage_notes
        .iter()
        .filter(|n| n.tool == "osv-scanner")
        .map(|n| crate::dep_audit::client_note_text(n, report.repos.len()))
        .collect();
    // Checked in full and nothing found: a failed, skipped or partial audit never reads as clean.
    let dependency_clean = dependency_claim::none_found(report);
    let dep_empty_line = if dependency_clean || !dep_rows.is_empty() {
        String::new()
    } else {
        dependency_claim::no_open_advisory(report, "The notes below say what was not checked.")
    };
    let (dep_summary_line, dep_worst, dep_more_line) = dependency_summary(&dep_rows);
    let audited_files = report.ledger.audited_dependency_files();
    let (checked_line, checked_listed, checked_more_line) =
        audited_dependency_summary(audited_files, report.repos.len() > 1);
    let dependency_snapshot = DependencySnapshotJson {
        rows: dep_rows,
        coverage_notes: dep_coverage_notes,
        clean: dependency_clean,
        empty_line: dep_empty_line,
        summary_line: dep_summary_line,
        worst: dep_worst,
        more_line: dep_more_line,
        upgrades_more_line: match dependency_upgrades
            .len()
            .saturating_sub(PDF_MAX_DEPENDENCY_UPGRADES)
        {
            0 => String::new(),
            n => crate::xlsx_export::vocabulary::more_in_sheet(
                n,
                crate::xlsx_export::vocabulary::FIX_PLAN,
            ),
        },
        upgrades: dependency_upgrades
            .into_iter()
            .take(PDF_MAX_DEPENDENCY_UPGRADES)
            .collect(),
        audited_files: audited_files
            .iter()
            .map(|f| AuditedDependencyFileJson {
                repo: f.repo.clone(),
                path: f.path.clone(),
                vendored: f.vendored,
            })
            .collect(),
        checked_line,
        checked_listed,
        checked_more_line,
    };

    // ── Executive summary ──────────────────────────────────────────────────────
    // Bug 4 / C5-4: informational (appendix) AND held (calibration-hedge, any severity) rows are
    // NOT curated action items — they sit outside the four-bucket partition, so `curated_total`
    // excludes BOTH and the self-checking narrative invariant
    // `do_now + do_next + plan + accepted == curated_total` still holds exactly.
    // `held_for_review_total` is the SINGLE reconciling count the executive summary and
    // methodology both show — see `ExecutiveSummaryJson::held_for_review`'s doc comment for why
    // this must be `informational.len() + held.len()`, not `informational.len()` alone (the
    // C5-4 regression this closes): a high/critical calibration hedge never lands in
    // `informational` (the hard "critical/high is never informational" invariant), but it is
    // still held out of every action tier via the separate `held` bucket, and must still count
    // toward "held for review" or the total silently undercounts every needs-review row above
    // medium severity.
    // The row tallies of the legacy summary fields (`curated_total`, `held_for_review`, `do_now`,
    // `do_next`, `plan`, `accepted`): ROWS of every kind, kept for machine readers for one
    // release. No client sentence prints them; every sentence reads the counts object. The legacy
    // `open` tally had no reader at all and is gone (#850).
    let held_for_review_total = matrix.informational.len() + matrix.held.len();
    let curated_total = code_findings.len() - held_for_review_total;
    let do_now = matrix.do_now.len();
    let do_next = matrix.do_next.len();
    let plan = matrix.plan.len();
    let accepted = matrix.accepted.len();
    // Calibration-review fix: rank by (severity desc, precondition_count asc, confidence) —
    // an unconditional critical must always outrank a critical whose own justification
    // records an exploit precondition (see `FindingRefJson::precondition_count`'s doc
    // comment), with confidence as the final tie-break. `Vec::sort_by_key` is a STABLE sort,
    // so two findings tied on all three keys keep their prior relative order (the severity/
    // provenance/location order the matrix bucket itself was already sorted by) — this is
    // purely a RANKING change, nothing is dropped or re-bucketed.
    let mut do_now_sorted = matrix.do_now.clone();
    do_now_sorted.sort_by_key(|f| {
        (
            severity_rank(&f.severity),
            f.precondition_count,
            f.confidence_rank,
        )
    });
    // The Fixes, the escalated places and the patterns of the reviewed report, worked out once. The
    // top three below reads the Fix facts, so an effort is counted once for a Fix however many
    // rules it closes.
    // FIX 4 (2026-09-13 review): `top3_do_now` still feeds the "Three things this week" box
    // below (the ONE place these findings are now named) — the exec-summary's own
    // `top_do_now` bullet list and blast-radius lead sentence are gone (see
    // `counts_prose::narrative`'s doc comment).
    //
    // Item #1: the three are three DISTINCT FIXES at three distinct places. Walk `do_now_sorted` in rank order and skip a
    // row whose Fix is already chosen, so one committed secret that six rules flag is one entry
    // however the rules rank. A report with no review tree has no Fix ids; its rows fall back to
    // the older test, one rule at a time (W24: three tables missing RLS are one thing).
    //
    // C6-B2 design point 3 still applies on top: a row that names a credential another chosen row
    // already names (`FindingRefJson::root_cause_keys`) is skipped, so two Fixes that are sites of
    // one leaked credential do not take two slots. A skipped row is simply not chosen for THIS
    // box; `do_now_sorted`/`matrix.do_now` are never mutated, so it still ships normally
    // everywhere else the report lists do-now findings.
    let mut top3_do_now: Vec<&FindingRefJson> = Vec::new();
    let mut selected_root_causes: std::collections::HashSet<&str> =
        std::collections::HashSet::new();
    let mut selected_rule_ids: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut selected_fixes: std::collections::HashSet<&str> = std::collections::HashSet::new();
    // A chosen Fix blocks every place it holds, and a chosen whole-file place blocks the lines of
    // its file, so the box always takes the next distinct change (two Fixes can share a place, and
    // a file and its lines are one secret).
    let mut selected_places: std::collections::HashSet<(&str, &str, usize)> =
        std::collections::HashSet::new();
    let mut selected_files: std::collections::HashSet<(&str, &str)> =
        std::collections::HashSet::new();
    // The files of chosen line places: a whole-file row of such a file is skipped too.
    let mut selected_line_files: std::collections::HashSet<(&str, &str)> =
        std::collections::HashSet::new();
    // The box lists only places that are First by the one place rule: a do-now row at a place
    // another row holds for a decision is not First, so the box is empty exactly when no problem
    // is First.
    // The places of every row of the matrix, by THE place rule (the box's own map of buckets
    // by place is gone, #285): the class of each, by its key.
    let class_at: std::collections::HashMap<_, crate::review_tree::FixClass> =
        crate::review_tree::places_of(
            matrix
                .do_now
                .iter()
                .chain(&matrix.do_next)
                .chain(&matrix.plan)
                .chain(&matrix.accepted)
                .chain(&matrix.informational)
                .chain(&matrix.held),
        )
        .into_iter()
        .map(|p| {
            (
                crate::review_tree::place_key(
                    &p.head.repo,
                    &p.head.path,
                    p.head.line,
                    &p.head.rule_id,
                    &p.head.place_subject,
                ),
                p.class,
            )
        })
        .collect();
    for f in &do_now_sorted {
        if top3_do_now.len() >= 3 {
            break;
        }
        let first_place = class_at
            .get(&crate::review_tree::place_key(
                &f.repo,
                &f.path,
                f.line,
                &f.rule_id,
                &f.place_subject,
            ))
            .is_some_and(|c| {
                *c == crate::review_tree::FixClass::Order(crate::review_tree::FixOrder::First)
            });
        if !first_place {
            continue;
        }
        if selected_places.contains(&(f.repo.as_str(), f.path.as_str(), f.line))
            || (f.line > 0 && selected_files.contains(&(f.repo.as_str(), f.path.as_str())))
            || (f.line == 0 && selected_line_files.contains(&(f.repo.as_str(), f.path.as_str())))
        {
            continue;
        }
        let shares_selected_root_cause = !f.root_cause_keys.is_empty()
            && f.root_cause_keys
                .iter()
                .any(|k| selected_root_causes.contains(k.as_str()));
        let repeats = if f.fix_id.is_empty() {
            selected_rule_ids.contains(f.rule_id.as_str())
        } else {
            selected_fixes.contains(f.fix_id.as_str())
        };
        if shares_selected_root_cause || repeats {
            continue;
        }
        if f.fix_id.is_empty() {
            selected_rule_ids.insert(f.rule_id.as_str());
        } else {
            selected_fixes.insert(f.fix_id.as_str());
        }
        top3_do_now.push(f);
        selected_places.insert((f.repo.as_str(), f.path.as_str(), f.line));
        for p in fix_index
            .fixes()
            .iter()
            .find(|x| x.id == f.fix_id)
            .into_iter()
            .flat_map(|x| &x.places)
        {
            selected_places.insert((p.repo.as_str(), p.path.as_str(), p.line));
            if p.line == 0 {
                selected_files.insert((p.repo.as_str(), p.path.as_str()));
            } else {
                selected_line_files.insert((p.repo.as_str(), p.path.as_str()));
            }
        }
        if f.line == 0 {
            selected_files.insert((f.repo.as_str(), f.path.as_str()));
        } else {
            selected_line_files.insert((f.repo.as_str(), f.path.as_str()));
        }
        selected_root_causes.extend(f.root_cause_keys.iter().map(String::as_str));
    }
    // W6: never a silent omission — one explicit sentence per pass that failed/timed out
    // this scan, shared verbatim between the summary and the methodology below.
    // W1: fold in a disclosure for EVERY stage-level ledger integrity gap — every scan-time
    // stage `report.ledger` already carried PLUS this function's own just-recorded
    // report-build-partition stage — deduped against whatever `report.failed_passes` already
    // carries (the real pipeline, `onboard::audit_repos`, pushes scan-time disclosures there
    // itself; a report built directly from a populated ledger, e.g. in tests, has none yet).
    // Rides the SAME existing `FailedPass` mechanism as every other disclosure, rather than a
    // parallel string list.
    let mut failed_passes_for_report = report.failed_passes.clone();
    let repo_label_for_ledger = report.repos.join(", ");
    for stage in report_ledger.stages() {
        if let Some(fp) = crate::scan_ledger::stage_disclosure(&repo_label_for_ledger, stage) {
            if !failed_passes_for_report.contains(&fp) {
                failed_passes_for_report.push(fp);
            }
        }
    }
    let mut failed_pass_notes =
        failed_pass_disclosures(&failed_passes_for_report, &report_ledger, opts.internal);
    // Client-report fix (2026-10-07 grading pass): a rule that declares mechanical/
    // architectural enforcement but has no wired detector IS a real pipeline gap worth
    // disclosing, but it is an ENGINEERING fact, not a client-facing one — the registry names
    // ("arch_checker registry", "gateway rule registry", "Semgrep mapping", ...) and the
    // per-rule repetition belong in the ledger (`camerata inspect` / `render_ledger_summary`)
    // and the logs, never in the deliverable. This used to call `rule_disclosure` once PER
    // excluded rule and push each as its own `FailedPass`, so a corpus with 19 such rules
    // printed 19 internal-vocabulary bullets, duplicated in both the executive summary and
    // methodology (38 bullets total, ~3 pages on a real export). The client gets exactly ONE
    // plain, factual sentence instead, and only when the count is nonzero.
    let no_wired_detector_count = report_ledger
        .rules_merged()
        .filter(|r| {
            !r.ran
                && r.skip_reason
                    .as_deref()
                    .unwrap_or("")
                    .contains(crate::scan_ledger::NO_WIRED_DETECTOR_REASON)
        })
        .count();
    if no_wired_detector_count > 0 {
        failed_pass_notes.push(format!(
            "{} {} no automatic check and {} not checked in this inspection.",
            noun(no_wired_detector_count, "rule", "rules"),
            if no_wired_detector_count == 1 {
                "has"
            } else {
                "have"
            },
            if no_wired_detector_count == 1 {
                "was"
            } else {
                "were"
            },
        ));
    }
    // W7 (G1/G3): non-dependency tool-coverage gaps reach the client artifacts — one concise
    // line per affected tool, through the SAME failed_passes channel the template already
    // renders in both the executive summary and the methodology. See
    // `tool_coverage_disclosures`'s doc comment for the honesty hole this closes.
    failed_pass_notes.extend(tool_coverage_disclosures_for(report, &report_ledger));
    let (narrative, is_override) = match &opts.executive_summary_override {
        Some(text) if !text.trim().is_empty() => (text.clone(), true),
        // The narrative is built from the counts object and nothing else.
        _ => (counts_prose::narrative(counts, review_state), false),
    };
    let failed_passes_more_line = counts_prose::more_line(
        failed_pass_notes
            .len()
            .saturating_sub(PDF_MAX_FAILED_PASS_NOTES),
        &PdfWordsJson::new().failed_passes_more,
    );
    let executive_summary = ExecutiveSummaryJson {
        narrative,
        is_override,
        // Source rows and dependency advisories read the counts object. The bucket tallies below
        // them are ROWS of every kind (legacy, one more release); no client sentence prints them.
        candidates_reviewed: counts.rows.total,
        excluded_false_positive: counts.rows.ruled_out,
        curated_total,
        held_for_review: held_for_review_total,
        dependency_advisories: counts.rows.dependency,
        do_now,
        do_next,
        plan,
        accepted,
        failed_passes: failed_pass_notes.clone(),
        failed_passes_more_line: failed_passes_more_line.clone(),
    };

    // ── Item 7: "If you only do three things this week" ───────────────────────
    // The same top (up to 3) do-now findings, plus a rough hour estimate per item and a total —
    // the sentence that turns remediation anxiety into a purchase order.
    let top3_efforts: Vec<Option<String>> = top3_do_now
        .iter()
        .map(|f| {
            fix_facts
                .get(&f.fix_id)
                .map(|x| x.effort.clone())
                .filter(|e| !e.is_empty())
                .or_else(|| f.effort.clone())
        })
        .collect();
    let three_things_items: Vec<ThreeThingsItemJson> = top3_do_now
        .iter()
        .zip(&top3_efforts)
        .map(|(f, effort)| {
            let (_, hours_label) = effort_hours_bounds(effort.as_deref());
            let fix = fix_facts.get(&f.fix_id);
            let rules: Vec<String> = fix.map(|x| x.rules.clone()).unwrap_or_default();
            let places = fix.map_or(1, |x| x.places.max(1));
            ThreeThingsItemJson {
                fix_id: f.fix_id.clone(),
                closes_line: crate::xlsx_export::vocabulary::closes_rules(&rules),
                places_line: if places > 1 {
                    crate::xlsx_export::vocabulary::places_count(places)
                } else {
                    String::new()
                },
                compared_line: f.compared_line.clone(),
                rules,
                places,
                headline: f.headline.clone(),
                repo: f.repo.clone(),
                path: f.path.clone(),
                line: f.line,
                place: format!(
                    "{} ({})",
                    crate::xlsx_export::vocabulary::place_text(&f.repo, &f.path, f.line),
                    f.counted_rule_id
                ),
                rule_id: f.rule_id.clone(),
                severity: f.severity.clone(),
                hours_label,
                // The Fix's business reason when there is one; else the rule's own authored
                // sentence. Never the technical reason or the reviewer's summary.
                impact: fix
                    .map(|x| x.why_business.clone())
                    .filter(|t| !t.is_empty())
                    .or_else(|| business_impact_for_rule(&f.counted_rule_id).map(str::to_string)),
            }
        })
        .collect();
    // The dependency fixes the Fix plan lists as First: the empty box says so.
    let dependency_fixes_first = sub_group_patterns
        .iter()
        .filter(|p| {
            p.is_dependency
                && p.to_do_places > 0
                && p.fix_order
                    == crate::review_tree::FixClass::Order(crate::review_tree::FixOrder::First)
        })
        .count();
    let total_hours_label =
        classification::total_hours_label_of(&top3_efforts, dependency_fixes_first);
    let three_things = ThreeThingsJson {
        items: three_things_items,
        total_hours_label,
    };

    // ── Cover ──────────────────────────────────────────────────────────────────
    let audited_refs: Vec<AuditedRefJson> = report
        .provenance
        .audited_refs
        .iter()
        .map(|r| AuditedRefJson {
            repo: r.repo.clone(),
            sha: r.sha.clone(),
            short_sha: r.sha.as_ref().map(|s| s.chars().take(7).collect()),
            branch: r.branch.clone(),
            dirty: r.dirty,
        })
        .collect();
    let stats = CoverStatsJson {
        // The Tasks by severity (#690), not the Fixes and not the rows: the dependency upgrades
        // of a repository are one Task, at the worst severity among them.
        critical: counts.tasks.by_severity.critical,
        high: counts.tasks.by_severity.high,
        medium: counts.tasks.by_severity.medium,
        low: counts.tasks.by_severity.low,
        accepted: counts.fixes.accepted,
        dependency_advisories: counts.rows.dependency,
    };
    // P6: hide the "Code volume" row entirely rather than ever render "0 characters"/"0
    // lines" — `None` whenever this run genuinely has no real line count (a compliance-blocked
    // AI-only request, or any other path that never read a local file).
    let code_volume = (report.code_lines > 0).then(|| CodeVolumeJson {
        lines: report.code_lines,
        by_language: report.code_lines_by_language.clone(),
        per_repo: if report.repos.len() > 1 {
            report
                .volume_by_repo
                .iter()
                .map(|v| CodeVolumeRepoJson {
                    repo: v.repo.clone(),
                    files: v.files,
                    lines: v.lines,
                })
                .collect()
        } else {
            Vec::new()
        },
    });
    // The version and both dates, from the one source the README and the manifest read (#720).
    let dates = version_dates(report);
    let cover = CoverJson {
        repos: report.repos.clone(),
        files_scanned: report.files_scanned,
        files_excluded: report.files_excluded,
        code_chars: report.code_chars,
        code_volume,
        audited_refs,
        audit_model: report.provenance.audit_model.clone(),
        calibration_model: report.provenance.calibration_model.clone(),
        model_stages: model_stages(report),
        model_backend: opts
            .model
            .as_ref()
            .map(|m| format!("{} ({})", m.backend, m.provider)),
        camerata_version: report.provenance.camerata_version.clone(),
        engine_commit: crate::ENGINE_COMMIT.map(str::to_string),
        corpus_version: corpus.map(camerata_rules::corpus_version),
        scanned_with: report.provenance.scanned_with.clone(),
        inspected_with: report
            .provenance
            .scanned_with
            .as_ref()
            .and_then(crate::onboard::ScanBuild::pdf_sentence),
        // The SCAN time, not the wall clock at serialization (see `generated_at_label`). The
        // cover prints it as the inspection date (#720).
        generated_at: dates.inspection_date.clone(),
        client_name: clean_client_name(&opts.client_name),
        project_title: opts.project_title.clone(),
        // `build_report_json` stays pure/no-I/O (per its own doc comment): it does NOT read
        // `CAMERATA_REPORT_BRAND`/`CAMERATA_REPORT_PREPARED_BY` itself. By the time `opts`
        // reaches here the HTTP handler has already called `ReportOptions::apply_env_defaults`
        // (which does the real env read), so `opts.brand`/`opts.prepared_by` already carry the
        // resolved precedence. Re-running them through the resolver here with `env: None` is
        // just the same blank/non-blank -> `Option<String>` normalization, not a second env
        // lookup, so a direct unit test (which never calls `apply_env_defaults`) still gets
        // correct precedence semantics by setting `opts.brand`/`opts.prepared_by` directly.
        prepared_by: resolve_prepared_by(opts, None),
        brand: resolve_brand(opts, None),
        stats,
        strip: counts_prose::cover_strip(counts),
        incremental_note: report.ledger.incremental().map(incremental_cover_note),
        internal_incomplete: internal_incomplete_marking(report, opts),
        replaces_note: report
            .ledger
            .rerun()
            .and_then(|r| r.version.as_ref())
            .map(replaces_cover_note),
        report_version: dates.number,
        version_dated: dates.dated,
    };

    // ── Methodology (M4: ported from the better sample copy, no dashes per S12) ────────
    // A project of several repos is several independent services, so the prose that speaks of
    // "the repository" or "the codebase" speaks of the repositories and the services instead.
    let multi_repo = report.repos.len() > 1;
    // Which finder ran, from the run record, and what a person read, from the review store (the
    // counts): the method text says only what happened.
    let method_facts = MethodFacts {
        finder: finder_of(report),
        review: counts.review.clone(),
        deterministic_deselected: deterministic_deselected(report),
        deselected_rules_listed: deselected_rules_listed(report),
    };
    let methodology = MethodologyJson {
        reconciliation: counts_prose::methodology_line(counts, review_state),
        candidates_reviewed: counts.rows.total,
        excluded_false_positive: counts.rows.ruled_out,
        held_for_review: held_for_review_total,
        next_steps: counts_prose::next_steps(counts, multi_repo, review_state, opts.internal),
        deterministic_note: {
            let base = deterministic_note_for(&method_facts, {
                let t = &report.ledger.input().skipped_totals.secret_only;
                t.ran.then(|| t.any())
            });
            let base = if pom_checked(report.ledger.audited_dependency_files()) {
                format!("{base} {MAVEN_DECLARED_ONLY}")
            } else {
                base
            };
            // A rerun of the deterministic stages on another build (#588) names both builds.
            match report.ledger.rerun() {
                Some(rerun) => format!("{base} {}", rerun.report_sentence()),
                None => base,
            }
        },
        ai_tier_note: ai_tier_note_for(
            review_state,
            coverage_gaps::repos_without_ai_review(report).len(),
            report.repos.len(),
            &method_facts,
        ),
        citation_note: RELATED_STANDARD_NOTE.to_string(),
        not_done: vec![
            OUTSIDE_THE_INSPECTION[0].to_string(),
            OUTSIDE_THE_INSPECTION[1].to_string(),
            if multi_repo {
                "No runtime or dynamic analysis; findings derive from the static state of the \
                 repos."
                    .to_string()
            } else {
                "No runtime or dynamic analysis; findings derive from the static state of the repo."
                    .to_string()
            },
            if multi_repo {
                "Row Level Security findings reflect each repo's migration history, not the live \
                 databases. Changes made in the Supabase dashboard that never landed in a \
                 migration are invisible to a repo inspection and must be confirmed against \
                 production."
                    .to_string()
            } else {
                "Row Level Security findings reflect the repo's migration history, not the live \
                 database. Changes made in the Supabase dashboard that never landed in a \
                 migration are invisible to a repo inspection and must be confirmed against \
                 production."
                    .to_string()
            },
            "No review of organizational controls, identity and access management or \
             infrastructure configuration."
                .to_string(),
            NOT_ASSESSED_LINE.to_string(),
        ],
        severity_scale_note: severity_scale_note_for(method_facts.finder),
        failed_passes: failed_pass_notes,
        failed_passes_more_line,
    };

    let priority_grid = build_priority_grid(&matrix, counts);

    // WO9 (design 3B item 1): the escalations and one pattern for each sub-group, worked out from
    // the reviewed report. The sentence is derived from the tree being exported, never copied from
    // what stage 2 recorded.
    // (The reviewed report's ledger block is already derived from its tree by `apply_overlay`.)
    let escalation_sentence = report
        .ledger
        .escalation()
        .map(crate::scan_ledger::EscalationBlock::sentence)
        .unwrap_or_default();
    // The PDF is a summary at every size: it lists no place, no card and no table of problems.
    // The matrix and the curated and held groups stay in the data for the release gate's dataset
    // checks, but `render_data_json` leaves them out of what the template reads.
    let site_total =
        crate::review_tree::distinct_places(code_findings.iter().flat_map(|(f, ..)| f.places()))
            .len();
    let escalation_cap = PDF_MAX_SERIOUS_PROBLEMS;
    let any_open_entry = escalated_items
        .iter()
        .any(|e| e.decision.starts_with(crate::xlsx_export::vocabulary::OPEN));
    let escalation_more_line = if escalated_items.len() > escalation_cap {
        crate::xlsx_export::vocabulary::more_in_sheet(
            escalated_items.len() - escalation_cap,
            crate::xlsx_export::vocabulary::FIX_PLAN,
        )
    } else {
        String::new()
    };
    let tasks = tasks_section_of(task_lines, counts);

    let framework_item_list =
        crate::xlsx_export::framework_items(reviewed, corpus, &opts.chosen_options, opts.internal);

    AuditReportJson {
        framework_items: FrameworkItemsPdfJson::of(&framework_item_list),
        framework_item_list,
        counts: counts.clone(),
        internal: opts.internal,
        site_total,
        words: PdfWordsJson::new(),
        key_terms_diagram: KeyTermsDiagramJson::new(counts),
        escalations: EscalationsJson {
            sentence: escalation_sentence,
            items: escalated_items,
            cap: escalation_cap,
            more_line: escalation_more_line,
            intro: format!(
                "{} in person, worst first. Each entry is one place, whatever the number of \
                 rules it breaks. Every place is on the {} sheet.",
                if review_state.is_draft() || any_open_entry {
                    "For review"
                } else {
                    "Reviewed"
                },
                crate::xlsx_export::vocabulary::ALL_PROBLEMS
            ),
            review_line: crate::xlsx_export::vocabulary::review_line(&counts.review),
        },
        tasks,
        conventions,
        sub_group_patterns,
        sub_group_patterns_note: crate::xlsx_export::no_tree_note(reviewed).to_string(),
        review_state,
        brand_mark: brand_kit_matches(cover.brand.as_deref()),
        confidentiality: confidentiality_marking(&report.provenance, opts),
        cover,
        executive_summary,
        three_things,
        scorecard: ScorecardJson {
            rows: scorecard_rows,
            footnote: crate::xlsx_export::vocabulary::scorecard_footnote(),
        },
        matrix,
        priority_grid,
        curated_findings,
        held_for_review_findings,
        patterns_across_services: patterns_across_services_json(report, corpus, dispositions),
        whats_healthy: WhatsHealthyJson {
            rules: healthy_rules,
            further_clean_count,
            dependency_clean,
        },
        rules_not_run,
        dependency_snapshot,
        methodology,
        coverage_gaps: coverage_gaps::CoverageGapsJson {
            rules_applied: coverage_gaps::rules_applied(report, corpus),
            ..coverage_gaps::coverage_gaps(report)
        },
        disclaimer: audit_report_disclaimer(report.repos.len()).to_string(),
    }
}

/// The advisories the PDF states: a count by severity, the worst few and a pointer to the
/// Dependencies sheet for the rest.
fn dependency_summary(
    rows: &[DependencyFindingJson],
) -> (String, Vec<DependencyFindingJson>, String) {
    if rows.is_empty() {
        return (String::new(), Vec::new(), String::new());
    }
    let mut sorted: Vec<&DependencyFindingJson> = rows.iter().collect();
    sorted.sort_by(|a, b| {
        severity_rank(&a.severity.to_ascii_lowercase())
            .cmp(&severity_rank(&b.severity.to_ascii_lowercase()))
            .then_with(|| a.package.cmp(&b.package))
    });
    let mut by_severity: Vec<(String, usize)> = Vec::new();
    for r in &sorted {
        let sev = r.severity.to_ascii_lowercase();
        match by_severity.iter_mut().find(|(s, _)| *s == sev) {
            Some((_, n)) => *n += 1,
            None => by_severity.push((sev, 1)),
        }
    }
    let counts: Vec<String> = by_severity
        .iter()
        .map(|(sev, n)| format!("{n} {sev}"))
        .collect();
    let summary = format!(
        "{}: {}",
        noun(rows.len(), "known vulnerability", "known vulnerabilities"),
        counts.join(", ")
    );
    let worst: Vec<DependencyFindingJson> = sorted
        .iter()
        .take(PDF_MAX_DEPENDENCIES)
        .map(|r| DependencyFindingJson {
            package: r.package.clone(),
            advisory: first_sentences(&r.advisory, 1, 160),
            severity: r.severity.clone(),
            repo: r.repo.clone(),
            decision: r.decision.clone(),
        })
        .collect();
    let more = if rows.len() > PDF_MAX_DEPENDENCIES {
        crate::xlsx_export::vocabulary::more_in_sheet(
            rows.len() - PDF_MAX_DEPENDENCIES,
            crate::xlsx_export::vocabulary::DEPENDENCIES,
        )
    } else {
        String::new()
    };
    (summary, worst, more)
}

/// The most audited dependency files the PDF lists; the workbook lists them all.
pub(crate) const PDF_MAX_AUDITED_FILES: usize = 12;

/// The Maven sentence, said once in the dependency section and once in the method text (and so in
/// the workbook note), whenever a pom.xml was checked. osv-scanner, run without network
/// resolution, reads the dependencies a pom.xml declares with an explicit version: a version that
/// comes from a parent POM is not resolved, and neither are the dependencies pulled in.
pub(crate) const MAVEN_DECLARED_ONLY: &str = "Dependencies declared with an explicit version in pom.xml files were checked. Dependencies whose version comes from a parent POM, and the dependencies they pull in, were not.";

/// Whether any audited dependency file is a pom.xml.
pub(crate) fn pom_checked(files: &[crate::scan_ledger::AuditedDependencyFile]) -> bool {
    files
        .iter()
        .any(|f| f.path.rsplit('/').next() == Some("pom.xml"))
}

/// The audited dependency files in the one order the PDF and the workbook both list them:
/// vendored files first (so the mark is visible even when the PDF lists only some), each group in
/// the order recorded.
pub(crate) fn audited_in_display_order(
    files: &[crate::scan_ledger::AuditedDependencyFile],
) -> Vec<&crate::scan_ledger::AuditedDependencyFile> {
    let mut ordered: Vec<&crate::scan_ledger::AuditedDependencyFile> = files.iter().collect();
    ordered.sort_by_key(|f| !f.vendored);
    ordered
}

/// One audited dependency file as a line: its path, led by the repo when the scan has several,
/// and ending "(vendored)" when it sits inside a folder of bundled outside code.
pub(crate) fn audited_file_label(
    f: &crate::scan_ledger::AuditedDependencyFile,
    multi_repo: bool,
) -> String {
    let lead = if multi_repo {
        format!("{}: ", f.repo)
    } else {
        String::new()
    };
    let mark = if f.vendored { " (vendored)" } else { "" };
    format!("{lead}{}{mark}", f.path)
}

/// The client-visible disclosure of which dependency files the audit was given: one sentence
/// (empty when none were), the first [`PDF_MAX_AUDITED_FILES`] as lines, and the "more in the
/// Dependencies sheet" line when some are left out.
pub(crate) fn audited_dependency_summary(
    files: &[crate::scan_ledger::AuditedDependencyFile],
    multi_repo: bool,
) -> (String, Vec<String>, String) {
    if files.is_empty() {
        return (String::new(), Vec::new(), String::new());
    }
    let vendored = files.iter().filter(|f| f.vendored).count();
    let mut line = format!("Dependency files checked: {}.", files.len());
    if vendored > 0 {
        line.push_str(&format!(
            " {vendored} of them {} vendored, meaning inside a folder of bundled outside code \
             such as a vendor folder.",
            if vendored == 1 { "is" } else { "are" }
        ));
    }
    if pom_checked(files) {
        line.push(' ');
        line.push_str(MAVEN_DECLARED_ONLY);
    }
    let listed: Vec<String> = audited_in_display_order(files)
        .into_iter()
        .take(PDF_MAX_AUDITED_FILES)
        .map(|f| audited_file_label(f, multi_repo))
        .collect();
    let more = if files.len() > PDF_MAX_AUDITED_FILES {
        crate::xlsx_export::vocabulary::more_in_sheet(
            files.len() - PDF_MAX_AUDITED_FILES,
            crate::xlsx_export::vocabulary::DEPENDENCIES,
        )
    } else {
        String::new()
    };
    (line, listed, more)
}

/// The workbook's version of the disclosure: the sentence and EVERY audited file, one per line,
/// or `None` when no dependency file was checked.
pub(crate) fn audited_dependencies_note(
    files: &[crate::scan_ledger::AuditedDependencyFile],
    multi_repo: bool,
) -> Option<String> {
    let (line, _, _) = audited_dependency_summary(files, multi_repo);
    if line.is_empty() {
        return None;
    }
    let mut note = line;
    for f in audited_in_display_order(files) {
        note.push('\n');
        note.push_str(&audited_file_label(f, multi_repo));
    }
    Some(note)
}

/// The first `sentences` sentences of `text` on one line, cut at a word at `max_chars`. `text` is
/// plain: it is never parsed for code spans.
pub(crate) fn first_sentences(text: &str, sentences: usize, max_chars: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    fix_text::join_plain(&cut_segments(
        vec![fix_text::Seg::Text(flat)],
        sentences,
        max_chars,
    ))
}

/// [`first_sentences`] of RAW fix text (code-span backticks intact), as text and code runs. A "."
/// inside code never ends a sentence, and the character limit never cuts inside a code span or a
/// tagged template: it cuts before the span, or after it when the span fits.
pub(crate) fn first_sentences_raw(
    raw: &str,
    sentences: usize,
    max_chars: usize,
) -> Vec<fix_text::Seg> {
    let flat = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let segs = fix_text::segments(&flat);
    // An ambiguous text is ONE prose run that holds backticks: the literal cut applies. Every
    // other caller of `cut_segments` behaves as before.
    if let [fix_text::Seg::Text(t)] = segs.as_slice() {
        if t.contains('`') {
            return cut_literal(t, sentences, max_chars);
        }
    }
    cut_segments(segs, sentences, max_chars)
}

/// The cut of a LITERAL fix text (the ambiguity rule's one prose run), for the PDF card only: the
/// workbook keeps the full text. The code between the first and the last backtick is never cut
/// inside, and no more than twice the cap is ever emitted.
/// - The region (first to last backtick) ends within twice the cap: show through the end of the
///   sentence that holds the last backtick (a "." or "?" inside the region is not a sentence end);
///   if that passes twice the cap, cut at a word after the region and add "...".
/// - The region ends beyond twice the cap: cut BEFORE the first backtick, at a word within the
///   cap, with "..." (even if only a few words remain). A first backtick at the very start leaves
///   nothing to show: the result is "..." alone.
fn cut_literal(t: &str, sentences: usize, max_chars: usize) -> Vec<fix_text::Seg> {
    let chars: Vec<char> = t.chars().collect();
    let first = chars.iter().position(|c| *c == '`').unwrap_or(0);
    let last = chars.iter().rposition(|c| *c == '`').unwrap_or(0);
    let hard = max_chars * 2;
    let ends_sentence = |i: usize| {
        matches!(chars[i], '.' | '!' | '?')
            && chars.get(i + 1).is_none_or(|n| n.is_whitespace())
            && chars
                .get(i + 2)
                .is_none_or(|n| n.is_uppercase() || !n.is_alphabetic())
    };
    let trim = |s: String| s.trim_end_matches([',', ';', ':', ' ']).to_string();
    let text = if last < hard {
        let mut end = chars.len();
        let mut seen = 0;
        for i in (0..chars.len()).filter(|i| *i < first || *i > last) {
            if ends_sentence(i) {
                seen += 1;
                if seen == sentences {
                    end = i + 1;
                    break;
                }
            }
        }
        let after_last = (last + 1..chars.len())
            .find(|&i| ends_sentence(i))
            .map_or(chars.len(), |i| i + 1);
        end = end.max(after_last);
        if end > hard {
            let at = (last + 1..hard)
                .rev()
                .find(|&i| chars[i] == ' ')
                .unwrap_or(hard);
            trim(chars[..at].iter().collect()) + "..."
        } else {
            chars[..end].iter().collect()
        }
    } else if first == 0 {
        "...".to_string()
    } else {
        let head = &chars[..first];
        let cut = if head.len() > max_chars {
            head[..max_chars]
                .iter()
                .rposition(|c| *c == ' ')
                .unwrap_or(max_chars)
        } else {
            head.len()
        };
        trim(head[..cut].iter().collect()) + "..."
    };
    vec![fix_text::Seg::Text(text)]
}

fn cut_segments(
    segs: Vec<fix_text::Seg>,
    sentences: usize,
    max_chars: usize,
) -> Vec<fix_text::Seg> {
    use fix_text::Seg;
    // One entry per character: the character, whether it is code, and its segment's index.
    let mut chars: Vec<(char, bool, usize)> = Vec::new();
    for (si, seg) in segs.iter().enumerate() {
        let (t, code) = match seg {
            Seg::Text(t) => (t, false),
            Seg::Code(t) => (t, true),
        };
        chars.extend(t.chars().map(|c| (c, code, si)));
    }
    // Guarded characters are never cut inside and never end a sentence: the code runs. `gid` says
    // which guarded span a character belongs to.
    let guard: Vec<bool> = chars.iter().map(|c| c.1).collect();
    let gid: Vec<usize> = chars.iter().map(|c| c.2).collect();
    let mut end = chars.len();
    let mut seen = 0;
    for (i, (c, _, _)) in chars.iter().enumerate() {
        let ends_sentence = !guard[i]
            && matches!(c, '.' | '!' | '?')
            && chars.get(i + 1).is_none_or(|n| n.0.is_whitespace())
            && chars
                .get(i + 2)
                .is_none_or(|n| n.0.is_uppercase() || !n.0.is_alphabetic());
        if ends_sentence {
            seen += 1;
            if seen == sentences {
                end = i + 1;
                break;
            }
        }
    }
    chars.truncate(end);
    let mut ellipsis = false;
    let mut at_word = false;
    if chars.len() > max_chars {
        ellipsis = true;
        let mut limit = max_chars;
        // A limit inside a code span backs up to before the span (the whole span when it is first).
        if limit < chars.len() && guard[limit] && gid[limit - 1] == gid[limit] {
            let id = gid[limit];
            let span_start = gid.iter().position(|g| *g == id).unwrap_or(0);
            if span_start > 0 {
                limit = span_start;
            } else {
                limit = chars.len();
                ellipsis = false;
            }
        }
        if ellipsis {
            // Cut at the last space outside code before the limit, else at the limit.
            let space = (0..limit).rev().find(|&i| chars[i].0 == ' ' && !guard[i]);
            at_word = space.is_some();
            chars.truncate(space.unwrap_or(limit));
        }
    }
    // Rebuild the runs from the kept characters.
    let mut out: Vec<Seg> = Vec::new();
    let mut last: Option<usize> = None;
    for (c, code, si) in &chars {
        if last != Some(*si) {
            out.push(if *code {
                Seg::Code(String::new())
            } else {
                Seg::Text(String::new())
            });
            last = Some(*si);
        }
        if let Some(Seg::Text(t) | Seg::Code(t)) = out.last_mut() {
            t.push(*c);
        }
    }
    if ellipsis {
        if let Some(Seg::Text(t)) = out.last_mut() {
            if at_word {
                let trimmed = t.trim_end_matches([',', ';', ':']).len();
                t.truncate(trimmed);
            }
            t.push_str("...");
        } else {
            out.push(Seg::Text("...".to_string()));
        }
    }
    out
}

/// The PDF's Tasks section (#690), from the Tasks in plan order:
///
/// * a line for each critical or high Task, grouped by area in the order the areas first appear,
///   at most [`PDF_MAX_TASK_LINES`] lines;
/// * a roll-up of the medium and low Tasks, counted by repo and area. No such Task has a line:
///   each is a row of the Tasks sheet and a ticket.
pub(crate) fn tasks_section_of(tasks: Vec<TaskLineJson>, counts: &ReportCounts) -> TasksJson {
    use crate::xlsx_export::vocabulary as v;
    let rank = |t: &TaskLineJson| counts::tier_rank(&t.severity.to_ascii_lowercase());
    let (listed, rest): (Vec<TaskLineJson>, Vec<TaskLineJson>) =
        tasks.into_iter().partition(|t| rank(t) <= 1);
    let total_lines = listed.len();
    // Over the cap, the least severe are cut, never a critical Task before a high one. The Tasks
    // kept stay in plan order.
    let kept: std::collections::HashSet<usize> = {
        let mut by_severity: Vec<usize> = (0..listed.len()).collect();
        by_severity.sort_by_key(|i| (rank(&listed[*i]), *i));
        by_severity.into_iter().take(PDF_MAX_TASK_LINES).collect()
    };
    let mut groups: Vec<TaskGroupJson> = Vec::new();
    for line in listed
        .into_iter()
        .enumerate()
        .filter(|(i, _)| kept.contains(i))
        .map(|(_, l)| l)
    {
        match groups.iter_mut().find(|g| g.area == line.area) {
            Some(g) => g.lines.push(line),
            None => groups.push(TaskGroupJson {
                area: line.area.clone(),
                lines: vec![line],
            }),
        }
    }
    let shown = total_lines.min(PDF_MAX_TASK_LINES);
    let more_line = if total_lines > shown {
        v::more_in_sheet(total_lines - shown, v::TASKS)
    } else {
        String::new()
    };

    let mut rollup: Vec<RollupRepoJson> = Vec::new();
    let rolled_up = rest.len();
    for t in &rest {
        // A Task counts once: under its repo, or apart when its Fixes are in several.
        let repo = match t.repos.as_slice() {
            [one] => one.as_str(),
            _ => v::ROLLUP_SEVERAL_REPOS,
        };
        let at = match rollup.iter().position(|r| r.repo == repo) {
            Some(at) => at,
            None => {
                rollup.push(RollupRepoJson {
                    repo: repo.to_string(),
                    ..RollupRepoJson::default()
                });
                rollup.len() - 1
            }
        };
        let entry = &mut rollup[at];
        entry.tasks += 1;
        let at = match entry.areas.iter().position(|a| a.area == t.area) {
            Some(at) => at,
            None => {
                entry.areas.push(RollupAreaJson {
                    area: t.area.clone(),
                    ..RollupAreaJson::default()
                });
                entry.areas.len() - 1
            }
        };
        if rank(t) == 2 {
            entry.areas[at].medium += 1;
        } else {
            entry.areas[at].low += 1;
        }
    }
    // The repos by name, the Tasks of several repos last.
    rollup.sort_by(|a, b| {
        (a.repo == v::ROLLUP_SEVERAL_REPOS, &a.repo)
            .cmp(&(b.repo == v::ROLLUP_SEVERAL_REPOS, &b.repo))
    });
    for area in rollup.iter_mut().flat_map(|r| r.areas.iter_mut()) {
        area.line = v::rollup_area_line(&area.area, area.medium, area.low);
    }
    TasksJson {
        cover_line: if counts.tasks.total == 0 {
            String::new()
        } else {
            v::tasks_cover_fixes(counts.tasks.total, counts.fixes.to_do)
        },
        intro: v::task_lines_intro(),
        groups,
        shown,
        more_line,
        rolled_up,
        rollup_intro: if rolled_up == 0 {
            String::new()
        } else {
            v::rollup_intro(rolled_up, shown)
        },
        rollup,
    }
}

// ── Typst compile ────────────────────────────────────────────────────────────────

/// The UNIX timestamp to stamp into the compiled PDF, read back out of the report's OWN stated
/// generation time (`cover.generated_at`, which [`generated_at_label`] derived from the scan
/// time).
///
/// Reading it back from the cover rather than taking a second `&ScanProvenance` parameter is
/// deliberate: it makes the PDF's metadata and the PDF's printed cover line the same fact by
/// construction, so they cannot disagree. The string was written in [`GENERATED_AT_FORMAT`],
/// so the round-trip is exact; `None` only if a caller hand-built an `AuditReportJson` with
/// some other string in that field.
fn creation_epoch(data_json: &str) -> Option<i64> {
    let data: serde_json::Value = serde_json::from_str(data_json).ok()?;
    let generated_at = data.get("cover")?.get("generated_at")?.as_str()?;
    chrono::NaiveDateTime::parse_from_str(generated_at.trim(), GENERATED_AT_FORMAT)
        .ok()
        .map(|naive| naive.and_utc().timestamp())
}

/// Serialize the PDF's data: the ONE `data.json` the Typst template reads. The release gate
/// inspects these exact bytes, so what it checks is byte-identical to what Typst renders.
pub fn render_data_json(json: &AuditReportJson) -> anyhow::Result<String> {
    let mut value = serde_json::to_value(json).context("could not serialize the report to JSON")?;
    // The PDF lists no problem, so the template reads none of the per-place lists. They stay in
    // the report for the release gate's dataset checks and are left out of the data Typst parses,
    // which keeps the PDF's data small at any size.
    if let Some(map) = value.as_object_mut() {
        for unread in UNREAD_BY_THE_TEMPLATE {
            map.remove(unread);
        }
    }
    // The template parses no backticks: Rust hands it the text and code runs, the same ones the
    // plain-text artifacts print (`fix_text::segments`), so the surfaces cannot drift.
    let seg_values = |segs: &[fix_text::Seg]| -> serde_json::Value {
        segs.iter()
            .map(|s| match s {
                fix_text::Seg::Text(t) => serde_json::json!({"code": false, "text": t}),
                fix_text::Seg::Code(t) => serde_json::json!({"code": true, "text": t}),
            })
            .collect::<Vec<_>>()
            .into()
    };
    for (i, item) in json.escalations.items.iter().enumerate() {
        let segs = if item.what_to_do_segments.is_empty() && !item.what_to_do.is_empty() {
            vec![fix_text::Seg::Text(item.what_to_do.clone())]
        } else {
            item.what_to_do_segments.clone()
        };
        if let Some(entry) = value.pointer_mut(&format!("/escalations/items/{i}")) {
            entry["what_to_do_segments"] = seg_values(&segs);
            entry["headline_segments"] = seg_values(&fix_text::segments(&item.headline));
        }
    }
    for (i, item) in json.three_things.items.iter().enumerate() {
        if let Some(entry) = value.pointer_mut(&format!("/three_things/items/{i}")) {
            entry["headline_segments"] = seg_values(&fix_text::segments(&item.headline));
        }
    }
    serde_json::to_string(&value).context("could not serialize the report to JSON")
}

/// The members of [`AuditReportJson`] that hold one entry for each problem or place. The
/// template reads none of them: the PDF is a summary, and every row is in the workbook and the
/// CSV files.
const UNREAD_BY_THE_TEMPLATE: [&str; 3] =
    ["matrix", "curated_findings", "held_for_review_findings"];

/// [`compile_pdf_from_data`] over a structured report, with no release gate. For tests only: it
/// exists in this crate's unit tests and in builds with the `test-support` feature (the crate's
/// integration tests and the command line's tests), never in a production build, so production
/// code cannot call it (#281). Production exports go through `release_gate::build_product_package`,
/// which keeps the `data.json` bytes so the release gate can inspect them. Because CI builds with
/// `--all-targets`, where `test-support` is on, a source scan
/// (`the_ungated_compile_is_not_called_by_production_code_outside_report_export`) backs this up.
#[cfg(any(test, feature = "test-support"))]
pub async fn compile_pdf(json: &AuditReportJson) -> anyhow::Result<Vec<u8>> {
    crate::release_gate::compile_without_the_gate(&render_data_json(json)?).await
}

// Test-only seam: a test that needs a different `typst` (a recording fake) scopes it onto ITS
// OWN task with `TYPST_PROGRAM.scope(path, fut)`. The override is task-local, so it can neither
// leak into a concurrently running test nor require changing the process-wide `PATH`, which is
// what made unrelated typst-using tests flaky when a sibling swapped `PATH` for a fake.
#[cfg(test)]
tokio::task_local! {
    pub(crate) static TYPST_PROGRAM: std::path::PathBuf;
}

/// The `typst` to run: the task-local test override if one is scoped, else the pinned Typst
/// Camerata provisions into its tooling folder, by its absolute path (#587,
/// [`crate::pinned_tools::typst`]). Never a `typst` from the user's `PATH`.
async fn typst_program() -> anyhow::Result<crate::pinned_tools::TypstCommand> {
    #[cfg(test)]
    if let Ok(p) = TYPST_PROGRAM.try_with(|p| p.clone()) {
        return Ok(crate::pinned_tools::TypstCommand {
            program: p.into_os_string(),
            path_env: None,
        });
    }
    crate::pinned_tools::typst_for_report()
        .await
        .map_err(anyhow::Error::msg)
}

/// The files the template reads besides `data.json`, written next to it for every compile: the
/// embedded fonts (W27: Inter for text, JetBrains Mono for code, both SIL OFL, licence files
/// beside them in `templates/fonts/`) and the brand kit's two logo marks. Embedded in the
/// binary like the template itself, so nothing has to ship alongside the server and the PDF
/// never depends on what fonts the exporting machine happens to have installed.
const TEMPLATE_ASSETS: [(&str, &[u8]); 7] = [
    (
        "fonts/Inter-Regular.ttf",
        include_bytes!("../templates/fonts/Inter-Regular.ttf"),
    ),
    (
        "fonts/Inter-Italic.ttf",
        include_bytes!("../templates/fonts/Inter-Italic.ttf"),
    ),
    (
        "fonts/Inter-SemiBold.ttf",
        include_bytes!("../templates/fonts/Inter-SemiBold.ttf"),
    ),
    (
        "fonts/Inter-SemiBoldItalic.ttf",
        include_bytes!("../templates/fonts/Inter-SemiBoldItalic.ttf"),
    ),
    (
        "fonts/JetBrainsMono-Regular.ttf",
        include_bytes!("../templates/fonts/JetBrainsMono-Regular.ttf"),
    ),
    (
        "brand-mark.svg",
        include_bytes!("../../../docs/design/brand/cantus-logo-mark.svg"),
    ),
    (
        "brand-mark-small.svg",
        include_bytes!("../../../docs/design/brand/cantus-logo-mark-small.svg"),
    ),
];

/// Which fonts Typst may draw from. Production uses [`FontSources::BundledFirst`]; the
/// embedding test uses [`FontSources::BundledOnly`] to prove the bundle alone renders the
/// report on a machine with no Inter or JetBrains Mono installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FontSources {
    /// `--font-path fonts`: Typst searches the bundled files BEFORE system fonts, so Inter
    /// and JetBrains Mono always come from the bundle, and a glyph neither has (a CJK path, an
    /// emoji) still falls back to a system font instead of rendering as a missing box.
    ///
    /// Production stays on this, deliberately: every character the bundled fonts cover is drawn
    /// from them on any machine, and forcing [`FontSources::BundledOnly`] would silently drop
    /// the characters they lack (the multi-byte path test pins that a report keeps an accented,
    /// CJK or emoji path and snippet). Installed fonts reach the output only for such a glyph.
    BundledFirst,
    /// `--font-path fonts --ignore-system-fonts`.
    BundledOnly,
}

/// Compile `data_json` (from [`render_data_json`]) into a PDF via a bundled Typst template.
/// Self-contained: the template
/// text is embedded in the binary (`include_str!`), so no external file needs to ship
/// alongside the server. Typst itself is the pinned one Camerata provisions (#587); when it cannot
/// be provisioned the compile fails with the reason, naming the tool.
///
/// Runs `typst compile report.typ report.pdf --root <tmpdir>` in a scratch temp dir (RAII
/// cleanup on drop) with a time budget that scales with the report (see [`typst_timeout`]),
/// with `SOURCE_DATE_EPOCH` pinned to the report's own
/// generation time (see [`creation_epoch`]). The template reads `data.json` via Typst's own
/// `json()` builtin — no `--input` plumbing needed.
///
/// Only the release module can call this: it asks for a [`ReleaseAssembly`], which nothing
/// outside `release_gate` can build (#281), and so does every function below it that runs Typst
/// ([`run_typst`], [`run_typst_within`]), so a submodule of this module cannot compile around it
/// either. A unit test builds the proof with `ReleaseAssembly::for_tests`.
pub(crate) async fn compile_pdf_from_data(
    release: &ReleaseAssembly,
    data_json: &str,
) -> anyhow::Result<Vec<u8>> {
    let (pdf, warnings) = run_typst(release, data_json, FontSources::BundledFirst).await?;
    if !warnings.trim().is_empty() {
        tracing::warn!(%warnings, "typst reported warnings while compiling the report");
    }
    Ok(pdf)
}

/// The least time Typst is given to compile a report, however small.
pub(crate) const TYPST_TIMEOUT_BASE: Duration = Duration::from_secs(30);

/// Time added for every site the PDF prints. Measured, not guessed: a synthetic report of
/// 30,000 sites compiled in about 22 seconds on a development laptop (0.75 ms a site, linear
/// from 2,000 sites up), so 5 ms a site is about six times what the measurement needs and
/// leaves room for a slower machine.
pub(crate) const TYPST_TIMEOUT_PER_SITE: Duration = Duration::from_millis(5);

/// The most time Typst is ever given. A report that needs more than this is too large to render
/// as one PDF, and the export says so rather than waiting on it.
pub(crate) const TYPST_TIMEOUT_CEILING: Duration = Duration::from_secs(15 * 60);

/// How long Typst may take to compile a report that prints `sites` sites: [`TYPST_TIMEOUT_BASE`]
/// plus [`TYPST_TIMEOUT_PER_SITE`] for each, never more than [`TYPST_TIMEOUT_CEILING`].
pub(crate) fn typst_timeout(sites: usize) -> Duration {
    let per_site = u32::try_from(sites)
        .ok()
        .and_then(|n| TYPST_TIMEOUT_PER_SITE.checked_mul(n));
    match per_site.and_then(|extra| TYPST_TIMEOUT_BASE.checked_add(extra)) {
        Some(total) => total.min(TYPST_TIMEOUT_CEILING),
        None => TYPST_TIMEOUT_CEILING,
    }
}

/// How many places the report covers, which the time budget scales with: the data Typst parses
/// holds a Fix for each group of them. Zero for data that does not parse, which gets the base
/// budget; a malformed document fails in Typst quickly, not slowly.
fn pdf_site_count(data_json: &str) -> usize {
    #[derive(serde::Deserialize, Default)]
    struct Probe {
        #[serde(default)]
        site_total: usize,
    }
    serde_json::from_str::<Probe>(data_json).map_or(0, |p| p.site_total)
}

/// The error for a compile that outlived its budget: the size of the report, the time it was
/// given and, when that was the ceiling, that the report is too large to render as one PDF.
fn typst_timeout_message(sites: usize, allowed: Duration) -> String {
    let secs = allowed.as_secs();
    if allowed >= TYPST_TIMEOUT_CEILING {
        format!(
            "typst compile timed out after {secs}s on a report of {sites} sites: that is the \
             ceiling ({}s) and the report is too large to render as one PDF. No PDF was produced.",
            TYPST_TIMEOUT_CEILING.as_secs()
        )
    } else {
        format!(
            "typst compile timed out after {secs}s on a report of {sites} sites (the time \
             allowed for that size: {}s plus {} ms a site). No PDF was produced.",
            TYPST_TIMEOUT_BASE.as_secs(),
            TYPST_TIMEOUT_PER_SITE.as_millis()
        )
    }
}

/// The compile itself: the PDF bytes and Typst's stderr (its warnings, on success). Given the
/// time [`typst_timeout`] allows for a report of this size. Asks for the release proof, like
/// [`compile_pdf_from_data`] (#281).
async fn run_typst(
    release: &ReleaseAssembly,
    data_json: &str,
    fonts: FontSources,
) -> anyhow::Result<(Vec<u8>, String)> {
    let allowed = typst_timeout(pdf_site_count(data_json));
    run_typst_within(release, data_json, fonts, allowed).await
}

/// [`run_typst`] with an explicit time budget. A compile that exceeds it is killed and fails the
/// export: whatever Typst had written is never read, so a partial PDF cannot ship. The one place
/// Typst is started, so it asks for the release proof too (#281).
async fn run_typst_within(
    _release: &ReleaseAssembly,
    data_json: &str,
    fonts: FontSources,
    allowed: Duration,
) -> anyhow::Result<(Vec<u8>, String)> {
    let tmp = tempfile::tempdir().context("could not create a temp dir for the PDF export")?;
    let data_path = tmp.path().join("data.json");
    let template_path = tmp.path().join("report.typ");
    let pdf_path = tmp.path().join("report.pdf");

    tokio::fs::write(&data_path, data_json)
        .await
        .context("could not write data.json")?;
    tokio::fs::write(
        &template_path,
        include_str!("../templates/audit_report.typ"),
    )
    .await
    .context("could not write report.typ")?;
    tokio::fs::create_dir_all(tmp.path().join("fonts"))
        .await
        .context("could not create the fonts dir for the PDF export")?;
    for (name, bytes) in TEMPLATE_ASSETS {
        tokio::fs::write(tmp.path().join(name), bytes)
            .await
            .with_context(|| format!("could not write {name}"))?;
    }

    let typst = typst_program().await?;
    let mut cmd = tokio::process::Command::new(&typst.program);
    if let Some(path) = &typst.path_env {
        cmd.env("PATH", path);
    }
    cmd.current_dir(tmp.path())
        .arg("compile")
        .arg("report.typ")
        .arg("report.pdf")
        .arg("--root")
        .arg(tmp.path())
        .arg("--font-path")
        .arg(tmp.path().join("fonts"));
    if fonts == FontSources::BundledOnly {
        cmd.arg("--ignore-system-fonts");
    }
    // Reproducibility: pin the PDF's creation timestamp instead of letting Typst read the wall
    // clock. Typst stamps that clock into FIVE places — the Info dict's `/CreationDate` and
    // `/ModDate`, the XMP packet's `xmp:CreateDate`, `xmp:ModifyDate`, `xmpMM:InstanceID` and
    // `xmpMM:DocumentID`, and the trailer's `/ID` (which it derives from content AND time) — so
    // two compiles of one report were never byte-identical and the product could not prove two
    // deliverables were the same report.
    //
    // `SOURCE_DATE_EPOCH` (the reproducible-builds standard) rather than the equivalent
    // `--creation-timestamp` flag: both exist on the installed Typst 0.15.0 and the flag is
    // documented as reading this very variable as its default, but an env var a Typst that
    // does not support the feature simply ignores, where an unrecognised ARGUMENT makes it exit
    // non-zero. A client machine on an older Typst degrades to today's behaviour instead of
    // failing the export outright.
    //
    // Verified against the installed Typst 0.15.0, not assumed: two compiles of identical
    // source two seconds apart are byte-for-byte identical with the variable set (XMP packet,
    // Info dict and trailer `/ID` all included) and differ without it.
    //
    // Set UNCONDITIONALLY. On the degenerate path where the report carries no parseable time,
    // an explicit `now` is still better than leaving the variable unset, because the server
    // process could otherwise inherit an unrelated `SOURCE_DATE_EPOCH` from its environment and
    // silently stamp a client deliverable with a build timestamp from somewhere else entirely.
    let epoch = creation_epoch(data_json).unwrap_or_else(|| chrono::Utc::now().timestamp());
    cmd.env("SOURCE_DATE_EPOCH", epoch.to_string());

    // Through the process tree (#867): on the timeout the dropped wait kills typst's whole group.
    let compile = camerata_process_tree::TreeCommand::output_tree(&mut cmd);
    let output = match tokio::time::timeout(allowed, compile).await {
        Ok(Ok(out)) => out,
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            anyhow::bail!(
                "could not start Typst ({}): it was not found",
                std::path::Path::new(&typst.program).display()
            );
        }
        Ok(Err(e)) => return Err(anyhow::Error::new(e).context("could not run typst")),
        Err(_elapsed) => anyhow::bail!(typst_timeout_message(pdf_site_count(data_json), allowed)),
    };

    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        anyhow::bail!("typst compile failed: {stderr}");
    }

    tokio::fs::read(&pdf_path)
        .await
        .map(|pdf| (pdf, stderr))
        .context("typst reported success but report.pdf was not found")
}

pub mod coverage_gaps;
pub(crate) mod fix_text;
mod foreign_key_tables;
pub(crate) mod heading_fix;
pub(crate) mod how_checked;
pub(crate) mod tool_not_run;
pub use coverage_gaps::{CoverageGapsJson, SkippedFileJson};

pub mod decisions_file;
pub mod model_stages;
pub use model_stages::{model_stages, ModelStageJson, ModelStagesJson};
pub mod overlay;
pub mod prose_checks;
pub mod row_facts;
pub mod tree_view;
pub mod unfold;
pub use overlay::{
    apply_overlay, apply_overlay_with_standards, edit_ids_of, is_reviewer_edited, key_for_added,
    re_mark_line, summary_fingerprint, AppliedEdit, MergeNote, ReviewedReport, StaleEditNote,
    SupersededNote,
};
pub use row_facts::{internal_triage, site_id, InternalTriage, RowFacts, RowFactsIndex};

#[cfg(test)]
mod addition_tests;
#[cfg(test)]
mod count_surfaces_drift_tests;
#[cfg(test)]
mod counts_surfaces_tests;
#[cfg(test)]
mod framework_citation_golden_tests;
#[cfg(test)]
mod order_rule_tests;
#[cfg(test)]
mod status_word_tests;

#[cfg(test)]
mod counts_tests;

#[cfg(test)]
mod coverage_gaps_tests;

#[cfg(test)]
mod patterns_open_tests;

#[cfg(test)]
mod unfold_tests;

#[cfg(test)]
mod wo9 {
    mod decisions_file_tests;
    mod edit_ids_tests;
    mod fix_tests;
    mod grouping_words_tests;
    mod pdf_tests;
    mod place_tests;
    mod plan_tests;
    mod possible_dup_tests;
    mod possible_fp_tests;
    mod readme_tests;
    mod review_level_tests;
    mod row_set_tests;
    mod signature_tests;
    mod sites_tests;
    mod stage2_tests;
    pub(super) mod support;
    mod tree_tests;
    mod why_tests;
    mod workbook_tests;
}

#[cfg(test)]
mod evidence_hold_tests;

#[cfg(test)]
mod engine_identity_tests;

#[cfg(test)]
mod fix_text_tests;

#[cfg(test)]
mod fn_batch_b_tests;

#[cfg(test)]
mod fn_batch_c_adjust_tests;

#[cfg(test)]
mod held_severity_text_tests;

#[cfg(test)]
mod severity_bounds_pin_tests;

#[cfg(test)]
mod fn_batch_c_dep_tests;

#[cfg(test)]
mod fn_batch_c_followup_tests;

#[cfg(test)]
mod method_truth_tests;
#[cfg(test)]
mod true_only_when_tests;

#[cfg(test)]
mod fn_batch_c_incremental_tests;

#[cfg(test)]
mod report_version_tests;

#[cfg(test)]
mod reviewed_wording_tests;

#[cfg(test)]
pub(crate) mod inspection_wording_tests;
#[cfg(test)]
mod major_wording_tests;

#[cfg(test)]
mod fn_batch_c_sites_tests;

#[cfg(test)]
mod fn_batch_a_followup_tests;

#[cfg(test)]
mod fn_batch_c_tests;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod export_invariants_gate;
