//! H4: what a scan did NOT cover, stated by path and by pass, so nothing is lost silently.
//!
//! Two kinds of gap reach the Coverage section of the PDF, the workbook's Coverage sheet and
//! `json/inspection.json`, all from the one [`coverage_gaps`] computation:
//!
//! - an AI scan pass that failed (a transport error, a refusal, or a reply that was still not
//!   JSON after its bounded retries) reads "pass failed, N files not reviewed by the AI pass",
//!   from the existing failed-pass record ([`crate::ai_audit::FailedPass::coverage_line`]);
//! - an auditable file the walk did not read (over the 1 MB size limit, or past the
//!   20,000-file limit) is listed by repo and path, from the scan ledger's input facts
//!   ([`crate::scan_ledger::ScanInputFacts::skipped_files`]).

use camerata_api_types::areas::{self, Area};
use camerata_api_types::package_paths::INSPECTION_JSON;
use serde::Serialize;

use crate::scan_ledger::{FileCapHit, SkipReason, SkippedTotals, SKIPPED_FILES_LISTED_PER_REASON};

/// The pass name a whole-repo AI review failure is recorded under (the intake side writes it,
/// every exporter reads it). Stable: a persisted report carries it.
pub const AI_REVIEW_ALL_PASSES: &str = camerata_api_types::failed_part::AI_REVIEW_ALL_PASSES;

/// The repos the advisory language-model tier did not run for, in report order. Two sources:
/// a run-wide block or no model call at all (the whole AI review produced nothing, so every repo
/// is listed) and a whole-repo failure recorded as a failed pass named [`AI_REVIEW_ALL_PASSES`].
pub fn repos_without_ai_review(report: &crate::onboard::ScanReport) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |repo: &str| {
        if !out.iter().any(|r| r == repo) {
            out.push(repo.to_string());
        }
    };
    // `provenance.audit_model` is stamped only when a model call was made, so `None` means no
    // model reviewed anything in this run (a deterministic-only scan, or every call blocked), but
    // for a rescan that found no file to read: it carries the review of every file on (#1839).
    //
    // An `ai_error` alone does not list every repo: it is the first whole-repo failure, and the
    // other repos may have been reviewed and carry findings. The repos that failed are the ones
    // with an [`AI_REVIEW_ALL_PASSES`] row below, so only those are listed. Saying the model did
    // not run for a repo whose AI findings are in the table would be a false claim the other way.
    //
    // The exception is an `ai_error` with no row at all (a report saved before the rows existed):
    // nothing says which repo failed, so none is assumed to have been reviewed.
    let has_row = report
        .failed_passes
        .iter()
        .any(|f| f.pass == AI_REVIEW_ALL_PASSES);
    if report.ai_blocked_reason.is_some()
        || !report.ai_review_ran_or_had_no_file_to_read()
        || (report.ai_error.is_some() && !has_row)
    {
        for repo in &report.repos {
            add(repo);
        }
    }
    for f in &report.failed_passes {
        if f.pass == AI_REVIEW_ALL_PASSES {
            add(&f.repo);
        }
    }
    out
}

/// The Coverage gaps for one report. Empty lists on a scan that covered everything.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CoverageGapsJson {
    /// One line per failed AI scan pass over files:
    /// `"<repo>, <pass>: pass failed, N files not reviewed by the AI pass"`.
    pub failed_ai_passes: Vec<String>,
    /// M11/M12: dependency-audit gaps, one line each: the audit did not run, or it left
    /// manifests unaudited because no lockfile covers them. Empty when osv-scanner ran
    /// everywhere it could.
    pub dependency_gaps: Vec<String>,
    /// The auditable files the scan did not read, in walk order per repo: at most
    /// [`SKIPPED_FILES_LISTED_PER_REASON`] per reason.
    pub skipped_files: Vec<SkippedFileJson>,
    /// The line under the PDF's list of skipped files when the list is longer than the PDF shows
    /// ("and 3 more ..."); empty when the PDF shows them all.
    #[serde(default)]
    pub skipped_files_more_line: String,
    /// Skipped files past that bound, counted but not named.
    pub skipped_beyond_cap_total: usize,
    /// One sentence counting every file the scan did not read, by reason, named or not ("12 files
    /// were not read for the inspection: 3 over the 1 MB file size limit, 9 beyond the 20,000-file limit.").
    /// `None` when every auditable file was read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped_summary: Option<String>,
    /// One sentence per repo that reached the file limit, with how many of its files were not
    /// scanned. The limit is a coverage limit on the run, not only a list of paths.
    pub file_limit_notes: Vec<String>,
    /// One sentence saying how many absorbed sites were not checked against their files (M5), and
    /// why. `None` when every absorbed site was checked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence_note: Option<String>,
    /// The sentence every renderer prints for them ("and K more skipped files ..."); `None`
    /// when the list is complete.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped_beyond_cap_note: Option<String>,
    /// H10: the rules that were checked against only the files in their language or declared
    /// scope, with how many, summed over the repos of the scan. Empty when every rule saw every
    /// file it could apply to.
    #[serde(default)]
    pub scope_limited_rules: Vec<ScopeLimitedRuleJson>,
    /// The one sentence every renderer prints for them; `None` when the list is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_limited_note: Option<String>,
    /// #855: each type of file nothing reads or lists, per repo, with how many files: "File type
    /// not recognized (.zzz, 2 files)". The files themselves are in `skipped_files`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unrecognized_types: Vec<RepoNoteJson>,
    /// #855: the areas whose rules ran on each repo, one entry per repo: "Rules applied: API
    /// Layer, Javascript, ...". Filled by [`rules_applied`], which needs the rule library; empty
    /// when the caller did not ask. A positive statement, not a gap: it is not counted by
    /// [`CoverageGapsJson::is_empty`], so a clean run still reads as clean.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules_applied: Vec<RepoNoteJson>,
    /// #855: one entry per detected language or framework with no rules of its own, per repo:
    /// "Kotlin: read under the general rules only; no rules written for Kotlin yet."
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub general_rules_only: Vec<RepoNoteJson>,
    /// #1787: per repo and language, the selected rules that were not run because the rules for
    /// that language were not applied, whether or not the repo has code in it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selected_rules_not_applied: Vec<RepoNoteJson>,
}

/// One Coverage statement about one repo (#855).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepoNoteJson {
    pub repo: String,
    pub text: String,
}

/// One rule that was checked against only part of the files, because of its scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScopeLimitedRuleJson {
    pub rule_id: String,
    /// Files the rule was checked against.
    pub files_checked: usize,
    /// Files the audit was handed: every file of the repositories, or on an incremental run
    /// only the files changed since the earlier inspection ([`Self::changed_files_only`]).
    pub files_total: usize,
    /// True when the counts are over the changed files of an incremental run, not all files.
    pub changed_files_only: bool,
    /// `language` or `declared`.
    pub scope: String,
}

/// The sentence for `rules` (non-empty), in plain words.
pub(super) fn scope_limited_sentence(rules: &[ScopeLimitedRuleJson]) -> Option<String> {
    let first = rules.first()?;
    let count = rules.len();
    Some(format!(
        "{count} {} checked only against the files in {} scope, not every file in the \
         repos (for example {}: {} of {}). The counts per rule are on the {} sheet and in \
         {INSPECTION_JSON}.",
        if count == 1 { "rule was" } else { "rules were" },
        if count == 1 { "its" } else { "their" },
        first.rule_id,
        first.files_checked,
        if first.changed_files_only {
            format!("the {} changed files", first.files_total)
        } else {
            format!("{} files", first.files_total)
        },
        crate::xlsx_export::vocabulary::RULES_CHECKED,
    ))
}

/// The "and K more" sentence for `omitted` skipped files that are named nowhere.
pub fn skipped_beyond_cap_sentence(omitted: usize) -> Option<String> {
    (omitted > 0).then(|| {
        format!(
            "and {omitted} more skipped {}, not listed (each list names the first {} per reason)",
            if omitted == 1 { "file" } else { "files" },
            SKIPPED_FILES_LISTED_PER_REASON
        )
    })
}

/// A file size as Coverage prints it, in the base the file size limit is written in (1 MB is
/// 1,048,576 bytes): bytes under a kilobyte, whole kilobytes (1,024 bytes) under a megabyte, then
/// megabytes to one decimal, rounded UP so a file over the limit never prints as 1.0 MB.
pub fn format_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    if bytes < KB {
        format!("{bytes} B")
    } else if bytes < MB {
        format!("{} KB", (bytes + KB / 2) / KB)
    } else {
        let tenths = (bytes * 10).div_ceil(MB);
        format!("{}.{} MB", tenths / 10, tenths % 10)
    }
}

/// `n` with a comma between each group of three digits ("20,000").
pub(crate) fn group_digits(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn files_noun(n: usize) -> &'static str {
    if n == 1 {
        "file was"
    } else {
        "files were"
    }
}

/// The sentence for `exempt` absorbed sites the evidence check did not apply to. `None` when none.
fn evidence_note_sentence(exempt: usize) -> Option<String> {
    (exempt > 0).then(|| {
        let (noun, pronoun) = if exempt == 1 {
            ("site was", "its file")
        } else {
            ("sites were", "their files")
        };
        format!(
            "{exempt} absorbed {noun} not checked against {pronoun}: they describe an impact \
             rather than quote code, belong to a summary row, sit in another repo or cite \
             no line."
        )
    })
}

/// The file limit a hit applied: the one it recorded, or the production limit for a ledger
/// written before it was recorded.
fn limit_of(hit: &FileCapHit) -> usize {
    if hit.limit == 0 {
        crate::onboard::files::HARD_CAP_FILES
    } else {
        hit.limit
    }
}

/// How a file past the limit of `repo` is described: "beyond the 3-file limit", naming the limit
/// that was applied. With no record of a hit for the repo (a ledger that predates it) the
/// production limit is named, which is what [`SkipReason::label`] says.
fn beyond_limit_label(hits: &[FileCapHit], repo: &str) -> String {
    match hits.iter().find(|h| h.repo == repo) {
        Some(hit) => format!("beyond the {}-file limit", group_digits(limit_of(hit))),
        None => SkipReason::BeyondFileCap.label(),
    }
}

/// The one sentence counting every file the scan did not read, by reason. `None` when none.
pub(super) fn skipped_summary_sentence(
    totals: &SkippedTotals,
    hits: &[FileCapHit],
) -> Option<String> {
    let core = skipped_core_sentence(totals, hits);
    // Files the inspection prunes (build output, vendored code, lockfiles) are not in the count
    // of files not read; what the secret search did over them is stated beside it, so Coverage
    // says exactly what each class got.
    let pruned = crate::onboard::secret_only::coverage_sentence(&totals.secret_only);
    match (core, pruned) {
        (Some(c), Some(p)) => Some(format!("{c} {p}")),
        (c, p) => c.or(p),
    }
}

fn skipped_core_sentence(totals: &SkippedTotals, hits: &[FileCapHit]) -> Option<String> {
    let total = totals.total();
    let patterns = never_read_sentence(totals.excluded_never_read);
    if total == 0 {
        return patterns;
    }
    // The limit named is the one every hit applied; repos that applied different limits are
    // summed under a plain "beyond the file limit".
    let beyond = match hits.split_first() {
        None => SkipReason::BeyondFileCap.label(),
        Some((first, rest)) if rest.iter().all(|h| limit_of(h) == limit_of(first)) => {
            format!("beyond the {}-file limit", group_digits(limit_of(first)))
        }
        Some(_) => "beyond the file limit".to_string(),
    };
    let parts: Vec<String> = [
        SkipReason::Oversize,
        SkipReason::BeyondFileCap,
        SkipReason::NotText,
        SkipReason::ExcludedByAgreement,
        SkipReason::LongLine,
        SkipReason::TooDeeplyNested,
        SkipReason::Generated,
        SkipReason::GeneratedUnsearched,
        SkipReason::NotInspectedType,
        SkipReason::NotInspectedVersionsOnly,
        SkipReason::SmartContract,
        SkipReason::Symlink,
        SkipReason::Submodule,
        SkipReason::NameNotText,
        SkipReason::BinaryFile,
        SkipReason::CompiledBuild,
        SkipReason::UnrecognizedType,
    ]
    .into_iter()
    .filter(|r| totals.of(*r) > 0)
    .map(|r| {
        let label = match r {
            SkipReason::BeyondFileCap => beyond.clone(),
            // These files are never billed, said here as the generated labels say it.
            SkipReason::NotInspectedType => {
                format!(
                    "{} (not billed)",
                    crate::onboard::files::not_inspected_in_a_list()
                )
            }
            SkipReason::NotInspectedVersionsOnly => format!(
                "{} (not billed)",
                crate::onboard::files::not_inspected_versions_in_a_list()
            ),
            SkipReason::SmartContract => crate::onboard::files::smart_contract_in_a_list(),
            SkipReason::BinaryFile => crate::onboard::files::binary_in_a_list(),
            SkipReason::CompiledBuild => crate::onboard::files::compiled_in_a_list(),
            SkipReason::UnrecognizedType => crate::onboard::files::unrecognized_type_in_a_list(),
            // Said as the other reasons are, in the middle of a list: "29 symbolic links (not read
            // through)".
            SkipReason::Symlink if totals.of(r) == 1 => {
                "symbolic link (not read through)".to_string()
            }
            SkipReason::Symlink => "symbolic links (not read through)".to_string(),
            SkipReason::Submodule if totals.of(r) == 1 => {
                "Git submodule that was not fetched (none of its files were read)".to_string()
            }
            SkipReason::Submodule => {
                "Git submodules that were not fetched (none of their files were read)".to_string()
            }
            // The sentence part says the cause; the label gives the full reason in the table.
            SkipReason::NameNotText => "with a file name that is not UTF-8 text".to_string(),
            _ => in_a_list(&r.label()),
        };
        format!("{} {label}", totals.of(r))
    })
    .collect();
    let mut sentence = format!(
        "{total} {} not read for the inspection: {}.",
        files_noun(total),
        parts.join(", ")
    );
    if let Some(secrets) = secret_search_sentence(totals, &beyond) {
        sentence.push(' ');
        sentence.push_str(&secrets);
    }
    if let Some(patterns) = patterns {
        sentence.push(' ');
        sentence.push_str(&patterns);
    }
    Some(sentence)
}

/// A reason that carries its own colon ("generated: searched for secrets and by the linters, not billed"),
/// worded for the middle of the summary line, where a second colon would read badly:
/// "generated (searched for secrets and by the linters, not billed)".
fn in_a_list(label: &str) -> String {
    match label.split_once(": ") {
        Some((head, rest)) => format!("{head} ({rest})"),
        None => label.to_string(),
    }
}

/// The sentence for Excluded by agreement patterns that match only files never read: patterns,
/// not skipped files. `None` when there are none.
fn never_read_sentence(patterns: usize) -> Option<String> {
    let marking = SkipReason::ExcludedNeverRead.label();
    match patterns {
        0 => None,
        1 => Some(format!("1 pattern is {marking}.")),
        n => Some(format!("{n} patterns are {marking}.")),
    }
}

/// What the secret checks did with the files not read for the inspection. A file over the file
/// size limit (up to the secret search ceiling) or with a long line is not read, billed or
/// counted but its contents are still searched for secrets; a file over the ceiling, past the
/// file limit or not text gets file-name checks only, and is said to be "not searched for
/// secrets". `None` when the deterministic floor did not run, or nothing needs saying.
fn secret_search_sentence(totals: &SkippedTotals, beyond: &str) -> Option<String> {
    if !totals.secret_search_ran {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    let ceiling = crate::onboard::files::secret_scan_label();
    if totals.secret_over_ceiling > 0 {
        parts.push(format!("{} over {ceiling}", totals.secret_over_ceiling));
    }
    if totals.secret_over_budget > 0 {
        parts.push(format!(
            "{} past the {} search budget for one run",
            totals.secret_over_budget,
            crate::onboard::files::secret_search_budget_label()
        ));
    }
    if totals.beyond_file_cap > 0 {
        parts.push(format!("{} {beyond}", totals.beyond_file_cap));
    }
    let not_text = totals.not_text + totals.secret_oversize_not_text;
    if not_text > 0 {
        parts.push(format!("{not_text} not UTF-8 text"));
    }
    // A file excluded by agreement is never opened, so it is not searched either.
    if totals.excluded_by_agreement > 0 {
        parts.push(format!(
            "{} excluded by agreement",
            totals.excluded_by_agreement
        ));
    }
    // A file of a type not inspected yet is never opened, so it is not searched either.
    if totals.not_inspected_type > 0 {
        parts.push(format!(
            "{} {}",
            totals.not_inspected_type,
            crate::onboard::files::not_inspected_in_a_list()
        ));
    }
    if totals.not_inspected_versions_only > 0 {
        parts.push(format!(
            "{} {}",
            totals.not_inspected_versions_only,
            crate::onboard::files::not_inspected_versions_in_a_list()
        ));
    }
    // Smart contract files, binary files, compiled code and packaged builds and files of a type
    // not recognized are never opened either (#855, #861, #996).
    if totals.smart_contract > 0 {
        parts.push(format!(
            "{} {}",
            totals.smart_contract,
            crate::onboard::files::smart_contract_in_a_list()
        ));
    }
    if totals.binary_file > 0 {
        parts.push(format!(
            "{} {}",
            totals.binary_file,
            crate::onboard::files::binary_in_a_list()
        ));
    }
    if totals.compiled_build > 0 {
        parts.push(format!(
            "{} {}",
            totals.compiled_build,
            crate::onboard::files::compiled_in_a_list()
        ));
    }
    if totals.unrecognized_type > 0 {
        parts.push(format!(
            "{} {}",
            totals.unrecognized_type,
            crate::onboard::files::unrecognized_type_in_a_list()
        ));
    }
    let unsearched = totals.secret_over_ceiling
        + totals.secret_over_budget
        + totals.beyond_file_cap
        + not_text
        + totals.excluded_by_agreement
        + totals.not_inspected_type
        + totals.not_inspected_versions_only
        + totals.smart_contract
        + totals.binary_file
        + totals.compiled_build
        + totals.unrecognized_type;
    let mut out: Vec<String> = Vec::new();
    if totals.secret_searched > 0 {
        out.push(format!(
            "{} of these files {} still searched for secrets.",
            totals.secret_searched,
            if totals.secret_searched == 1 {
                "was"
            } else {
                "were"
            }
        ));
    }
    if unsearched > 0 {
        out.push(format!(
            "{unsearched} {} not searched for secrets: {}.",
            files_noun(unsearched),
            parts.join(", ")
        ));
    }
    (!out.is_empty()).then(|| out.join(" "))
}

/// One sentence per repo that reached the file limit, naming the limit that was applied and the
/// number of files not read for the inspection.
fn file_limit_sentences(hits: &[FileCapHit]) -> Vec<String> {
    hits.iter()
        .map(|h| {
            let limit = group_digits(limit_of(h));
            format!(
                "{} reached the {limit}-file limit, so the inspection read the first {limit} files in \
                 path order. {} {} not read for the inspection.",
                h.repo,
                h.not_scanned,
                files_noun(h.not_scanned),
            )
        })
        .collect()
}

/// One file the scan did not read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkippedFileJson {
    pub repo: String,
    pub path: String,
    /// Machine-readable reason: `oversize` or `beyond_file_cap`.
    pub reason_code: SkipReason,
    /// The client-facing reason, as the Coverage section states it.
    pub reason: String,
    /// The file's size in bytes, when the walk could measure it.
    pub size_bytes: Option<u64>,
    /// The size as the Coverage section prints it ("612 KB"); empty when unknown.
    pub size: String,
    /// The PDF counts this file and doesn't name it. Absent for every other file.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub picture_or_font: bool,
}

impl CoverageGapsJson {
    pub fn is_empty(&self) -> bool {
        self.failed_ai_passes.is_empty()
            && self.dependency_gaps.is_empty()
            && self.skipped_files.is_empty()
            && self.skipped_beyond_cap_total == 0
            && self.skipped_summary.is_none()
            && self.file_limit_notes.is_empty()
            && self.evidence_note.is_none()
            && self.scope_limited_rules.is_empty()
            && self.unrecognized_types.is_empty()
            && self.general_rules_only.is_empty()
            && self.selected_rules_not_applied.is_empty()
    }
}

/// The Coverage gaps for `report`. Pure, and the only derivation: the PDF data, the workbook
/// and `json/inspection.json` all call it (or reuse its output), so they cannot disagree.
pub fn coverage_gaps(report: &crate::onboard::ScanReport) -> CoverageGapsJson {
    let mut failed_ai_passes: Vec<String> = report
        .failed_passes
        .iter()
        .filter(|f| {
            f.files_not_reviewed > 0 || f.pass == crate::onboard::secret_only::FAILED_PASS_NAME
        })
        .map(crate::ai_audit::FailedPass::coverage_line)
        .collect();
    // A repo the AI tier did not run for gets a line even when no file count was recorded.
    for repo in repos_without_ai_review(report) {
        let already_listed = report
            .failed_passes
            .iter()
            .any(|f| f.repo == repo && f.pass == AI_REVIEW_ALL_PASSES && f.files_not_reviewed > 0);
        if !already_listed {
            failed_ai_passes.push(format!(
                "{repo}, {AI_REVIEW_ALL_PASSES}: the advisory language-model review did not run"
            ));
        }
    }
    let dependency_gaps = dependency_gaps(report);
    let input = report.ledger.input();
    let skipped_files: Vec<SkippedFileJson> = input
        .skipped_files
        .iter()
        .map(|s| SkippedFileJson {
            repo: s.repo.clone(),
            path: s.path.clone(),
            reason_code: s.reason,
            reason: if s.reason == SkipReason::BeyondFileCap {
                beyond_limit_label(&input.file_cap_hits, &s.repo)
            } else {
                s.reason.label()
            },
            size_bytes: s.bytes,
            size: s.bytes.map(format_size).unwrap_or_default(),
            picture_or_font: super::marking::is_picture_or_font(&s.path),
        })
        .collect();
    let scope_limited_rules: Vec<ScopeLimitedRuleJson> = report
        .ledger
        .scope_limited_rules()
        .into_iter()
        .map(|(rule_id, scope)| ScopeLimitedRuleJson {
            rule_id: rule_id.to_string(),
            files_checked: scope.checked,
            files_total: scope.of,
            changed_files_only: scope.changed_files_only,
            scope: scope.kind.clone(),
        })
        .collect();
    let named = skipped_files.iter().filter(|s| !s.picture_or_font).count();
    let skipped_files_more_line = super::counts_prose::more_line(
        skipped_files.len() - named.min(super::marking::PDF_MAX_SKIPPED_FILES),
        &super::PdfWordsJson::new().skipped_files_more,
    );
    CoverageGapsJson {
        failed_ai_passes,
        dependency_gaps,
        skipped_files,
        skipped_files_more_line,
        skipped_beyond_cap_total: input.skipped_beyond_cap_total,
        skipped_beyond_cap_note: skipped_beyond_cap_sentence(input.skipped_beyond_cap_total),
        skipped_summary: skipped_summary_sentence(&input.skipped_totals, &input.file_cap_hits),
        file_limit_notes: file_limit_sentences(&input.file_cap_hits),
        evidence_note: evidence_note_sentence(report.ledger.evidence_check().site_exempt),
        scope_limited_note: scope_limited_sentence(&scope_limited_rules),
        scope_limited_rules,
        unrecognized_types: input
            .unrecognized_types
            .iter()
            .map(|t| RepoNoteJson {
                repo: t.repo.clone(),
                text: crate::onboard::files::type_line_in_group(t.group(), &t.extension, t.files),
            })
            .collect(),
        rules_applied: Vec::new(),
        general_rules_only: general_rules_only(report),
        selected_rules_not_applied: selected_rules_not_applied(report),
    }
}

/// #855: one entry per detected language or framework of each repo with no rule group of its own
/// (`onboard::propose::general_rules_only_lines`) or whose rules were off in this inspection
/// (#1787), in report order.
pub fn general_rules_only(report: &crate::onboard::ScanReport) -> Vec<RepoNoteJson> {
    let parking = report.ledger.parked_rules().parking();
    repo_notes(report, |stack| {
        crate::onboard::propose::general_rules_only_lines(stack, &parking)
    })
}

/// #1787: the selected rules this inspection did not run for their language, one entry per repo
/// and language. A project keeps such a rule for a repo whatever code the repo has now, so the
/// entry says nothing about how the repo was read.
pub fn selected_rules_not_applied(report: &crate::onboard::ScanReport) -> Vec<RepoNoteJson> {
    let parked = report.ledger.parked_rules();
    repo_notes(report, |stack| parked.not_run_lines(&stack.repo))
}

/// `lines` of each repo's stack, each with its repo.
fn repo_notes(
    report: &crate::onboard::ScanReport,
    lines: impl Fn(&crate::onboard::RepoStack) -> Vec<String>,
) -> Vec<RepoNoteJson> {
    report
        .stacks
        .iter()
        .flat_map(|stack| {
            lines(stack).into_iter().map(|text| RepoNoteJson {
                repo: stack.repo.clone(),
                text,
            })
        })
        .collect()
}

/// #855: the rule groups applied to each repo of `report`, one entry per repo in report order:
/// the groups (the library's own areas, as the scorecard names them) of every rule that ran on
/// the repo. Without the library the groups cannot be named, and the entry says so instead of
/// leaving the repo out. A repo on which no rule ran says that.
pub fn rules_applied(
    report: &crate::onboard::ScanReport,
    corpus: Option<&camerata_rules::RuleSet>,
) -> Vec<RepoNoteJson> {
    report
        .repos
        .iter()
        .map(|repo| {
            let text = match corpus {
                None => "Rules applied: not stated, because the rule library was not loaded \
                         for this export."
                    .to_string(),
                Some(corpus) => {
                    let ran: std::collections::BTreeSet<Option<Area>> = report
                        .ledger
                        .rules()
                        .filter(|e| e.ran && (e.repo == *repo || e.repo.is_empty()))
                        .filter_map(|e| corpus.get_by_id(&e.rule_id))
                        .map(|rule| crate::review_tree::area_of_rule(rule.id_str(), Some(corpus)))
                        .collect();
                    // In the order of the list, with the rules of no area last.
                    let (none, some): (Vec<_>, Vec<_>) = ran.into_iter().partition(Option::is_none);
                    let names = some.into_iter().chain(none).map(areas::label_of);
                    let groups: Vec<&str> = names.collect();
                    if groups.is_empty() {
                        "Rules applied: none ran on this repository.".to_string()
                    } else {
                        format!("Rules applied: {}.", groups.join(", "))
                    }
                }
            };
            RepoNoteJson {
                repo: repo.clone(),
                text,
            }
        })
        .collect()
}

/// The dependency-audit gaps of `report`: every osv-scanner coverage note that does not prove a
/// clean check (see [`crate::dep_audit::note_proves_clean`]), as a sentence with its first
/// letter capitalised. A repo with no lockfiles at all is a completed check, not a gap.
pub fn dependency_gaps(report: &crate::onboard::ScanReport) -> Vec<String> {
    let mut gaps: Vec<String> = Vec::new();
    // An audit that never started, or that ran in no repo, may leave no note of its own.
    let failure_noted = report
        .coverage_notes
        .iter()
        .any(|n| n.tool == "osv-scanner" && !crate::dep_audit::note_proves_clean(n));
    if report.provenance.osv_scanner_version.is_none()
        || (!super::dependency_claim::audit_ran(report) && !failure_noted)
    {
        gaps.push(
            "Dependency audit (osv-scanner) did not run in this inspection, so known vulnerable \
             dependencies were not checked."
                .to_string(),
        );
    }
    gaps.extend(
        report
            .coverage_notes
            .iter()
            .filter(|n| n.tool == "osv-scanner")
            .filter(|n| !crate::dep_audit::note_proves_clean(n))
            .map(|n| {
                let rendered = crate::dep_audit::client_note_text(n, report.repos.len());
                let message = rendered.trim();
                let mut chars = message.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            }),
    );
    gaps
}
