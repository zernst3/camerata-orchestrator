//! The product-export assembly, and the release gate that stands between it and the client
//! (docs/design/2026-10-23_secret-redaction-and-release-gate.md section 7).
//!
//! One path to zip bytes: [`build_product_package`] assembles everything one product export
//! consists of (the PDF's data and the compiled PDF, the workbook, `json/inspection.json`, the CSV and
//! JSON datasets, the README and the provenance), and [`release`] is the ONLY function the three
//! real exporters (the HTTP `export_product`, `camerata inspect --export`, the sample generator)
//! call to obtain zip bytes. [`release`] zips the package, then runs every check over the
//! archive it just built, so what is checked is the exact bytes that would ship, and refuses it
//! if any check finds a problem. A source-grep test pins that no other production code calls
//! `build_product_zip(`.
//!
//! Only this module can compile the client's PDF (#281). What is guarded, and how:
//! - **By the compiler.** Every function that runs Typst over the report template
//!   (`report_export::compile_pdf_from_data`, and below it `run_typst` and `run_typst_within`)
//!   asks for a [`ReleaseAssembly`], whose one field is private to this module, so no code
//!   outside `release_gate`, a submodule of `report_export` included, can compile. Forging the
//!   proof without the field needs `unsafe`, which the crate forbids (`#![forbid(unsafe_code)]`
//!   in `lib.rs` and the workspace lint table). The ungated test wrapper
//!   `report_export::compile_pdf` (and [`compile_without_the_gate`] behind it) exists only in
//!   test builds (`cfg(test)` or the `test-support` feature), so a production build does not
//!   have it.
//! - **By source scans, where privacy cannot reach** (`release_gate/pdf_guard_tests.rs`): this
//!   module's own submodules see its private field, so a scan holds that only the assembly and
//!   the test wrapper build the proof; CI builds with `--all-targets`, where `test-support` is
//!   on, so a scan refuses a production call to `compile_pdf` or [`compile_without_the_gate`];
//!   and a scan of `report_export/` refuses a submodule that resolves Typst or embeds the
//!   template on its own. Each scan filters test files on the path inside the crate and proves
//!   it read production files.
//!
//! The checks, in order: secrets, dataset set, dataset parity, row parity, severity and kind
//! counts, finding content, reviewer decision on unverified evidence, reviewer decision on every
//! critical and every unsure finding, confidentiality marking,
//! manifest, provenance
//! (see [`CheckId`]). The comparison logic lives in [`consistency`]; the export tests call those
//! same functions, so the test and the runtime check cannot drift.

mod archive;
mod at;
mod checks_check;
mod consistency;
mod contradictions;
#[allow(
    dead_code,
    reason = "built but not yet enforced: work order C wires the counts check into gate_report"
)]
mod counts_check;
pub mod engine_check;
pub mod evidence;
mod fix_heading;
pub(crate) mod framework_claims;
mod framework_items_check;
mod framework_refs_check;
mod grid_places;
pub mod held;
pub mod holds;
pub mod junk;
mod key_values;
pub mod needs_decision;
mod operator_only;
// Public so a test can check the operator roots the gate builds (#592), not a copy of them.
pub mod operator_paths;
mod plan_check;
mod reading;
mod report;
pub mod rule_claim;
pub(crate) mod secrets;
mod severity_as_shown;
pub(crate) mod side_by_side;
pub mod split_rules;
mod sweeps;
mod tasks_check;
pub(crate) mod text_style;
pub mod tool_claim;
pub mod unsynced;

use crate::export_progress::Progress;
use crate::report_export::{AuditReportJson, ReportOptions, ReviewedReport};
use crate::xlsx_export::FindingsExport;
use crate::ManifestProvenance;
use camerata_api_types::export_progress::ExportStep;
use camerata_api_types::package_paths::{INSPECTION_JSON, MANIFEST_JSON, README_TXT};
use side_by_side::Checks;

pub use archive::{
    read_zip_entries, xlsx_cells, xlsx_header_footers, xlsx_sheet_grid, xlsx_sheet_grid_with_notes,
    xlsx_sheet_names, xlsx_strings, XlsxCell, XlsxHeaderFooter,
};
pub use consistency::{
    client_readme_problems, compare_csv_to_json, count_reconciliation_problems, counts_problems,
    csv_formula_problems, dataset_parity_problems, dataset_set_problems, fix_archive_problems,
    fix_report_problems, marking_problems, merged_rule_fix_problems, package_stem,
    parse_readme_provenance, patterns_clean_cell_problems, patterns_section_problems,
    pdf_count_reconciliation_problems, pdf_marking_problems, place_archive_problems, row_parity,
    verify_manifest, verify_readme_provenance, version_date_problems, ReadmeProvenance,
};
pub use report::{CheckId, CheckOutcome, GateFailure, GateReport, Problem};

/// Everything one product export consists of, built by [`build_product_package`] and nothing else.
pub struct ProductPackage {
    /// `camerata-inspection-{repo}-{sha}`: the shared filename stem.
    pub stem: String,
    /// The PDF's input data, structured.
    pub report_json: AuditReportJson,
    /// The EXACT bytes `compile_pdf_from_data` handed to Typst. The template's only data source
    /// is this string, so every client-visible dynamic string in the PDF is in it.
    pub data_json: String,
    /// The compiled PDF.
    pub pdf: Vec<u8>,
    /// The workbook.
    pub xlsx: Vec<u8>,
    /// The rows behind `json/inspection.json` (and the workbook's "All Findings" sheet).
    pub findings_export: FindingsExport,
    /// `json/inspection.json`, serialized.
    pub findings_json: Vec<u8>,
    /// `csv/*.csv` then `json/*.json`.
    pub datasets: Vec<(String, Vec<u8>)>,
    /// `README.txt`.
    pub readme: String,
    /// The provenance the README and `manifest.json` both render.
    pub provenance: ManifestProvenance,
    /// M5: the rows marked `evidence_unverified` that carry no reviewer decision in the export
    /// request, one problem each. Worked out where the dispositions are in hand (the assembly) and
    /// recorded by [`release`], because the zip holds the rows but not who decided them.
    pub undecided_unverified_evidence: Vec<Problem>,
    /// Changes the review screen made that the decision store does not hold yet, one problem
    /// each (from the export request's `unsynced_changes`), and the checks saved only in part.
    pub unsynced_reviewer_changes: Vec<Problem>,
    /// Findings the reviewer restored after the engine threw them out that carry no decision
    /// since, one problem each (A12 item 2).
    pub restored_without_decision: Vec<Problem>,
    /// Problems split out of one the reviewer ruled out that carry no decision of their own, one
    /// problem each.
    pub split_out_without_decision: Vec<Problem>,
    /// Sites the Engine Check said No to that carry no correction, one problem each, and one
    /// problem when the Engine Check file cannot be read (design A2b).
    pub engine_check_no_without_correction: Vec<Problem>,
    /// A rule split between options with no decision (Zach, 2026-11-20).
    pub split_rules_without_decision: Vec<Problem>,
    /// M4: the rows marked as junk (`junk_finding::JUNK_CONTENT_CAPTURE`) that carry no reviewer
    /// decision in the export request, one problem each. Worked out beside the evidence check, for
    /// the same reason, and recorded by [`release`] under the content check.
    pub undecided_junk_content: Vec<Problem>,
    /// Outside review item 2: the rows shown at critical severity, and the rows the finder was
    /// unsure of, that carry no reviewer decision in the export request, one problem each.
    pub critical_or_unsure_without_decision: Vec<Problem>,
    /// The rows whose severity a rule's bound would still move at export, one problem each
    /// ([`severity_as_shown`]).
    pub severity_not_as_shown: Vec<Problem>,
    /// The folders of the operator's own machine no client file may name ([`operator_paths`]),
    /// worked out when the package was assembled: the home directory at that moment, the state,
    /// scan copy and temp folders, and each repo's clone folder.
    pub operator_roots: Vec<String>,
    /// The texts the reviewer accepted as they are ([`crate::client_wording`]): the wording check
    /// reports no word inside one.
    pub accepted_texts: Vec<String>,
    /// Where the summary's claim about missing preview tools and the ledger disagree
    /// ([`tool_claim::problems`]). Checked for every package, an internal one too: the claim is
    /// false whoever reads it. Recorded under the content check.
    pub tool_claim_problems: Vec<Problem>,
    /// Where a surface calls a rule checked, clean or healthy that the ledger never shows as run
    /// ([`rule_claim::problems`]). Checked for every package, an internal one too. Recorded under
    /// the content check.
    pub rule_claim_problems: Vec<Problem>,
    /// #1772: the fixes as they were written for their rows. The gate holds the printed ones
    /// against them.
    pub own_fixes: Vec<fix_heading::OwnFix>,
    /// The package is for the operator's own review. Only an internal package may record an
    /// incomplete run, and only [`release_internal`] releases it.
    pub internal: bool,
    /// The key values the run's secret search found (#924), from the report's ledger: no file of
    /// the package, nor the PDF's data, may hold one ([`key_values`]).
    pub key_values: crate::key_values::KeyValueRecord,
    /// What the gate's sweeps found in each file so far, so the pass over the archive that ships
    /// sweeps only what changed since the pass before the compile (#1715, [`sweeps`]).
    sweeps: sweeps::Sweeps,
    /// Who hears how far the gate is.
    progress: Progress,
}

/// Proof that the caller is the release module, and the only way to compile the client's PDF:
/// [`crate::report_export::compile_pdf_from_data`] takes one, and so do the two functions below
/// it that run Typst. Its one field is private, so only code inside `release_gate` can build it,
/// and the compiler (not a list of files) refuses a PDF compiled anywhere else (#281). It is
/// neither `Clone` nor `Default` and nothing hands one out. It is built in exactly two places:
/// the assembly, on its own stack after the gate's checks, and the test-build wrapper
/// [`compile_without_the_gate`]. Unit tests use `ReleaseAssembly::for_tests`, which is
/// `cfg(test)`.
///
/// Inside the release module the compiler cannot tell the assembly from its submodules; the
/// test `inside_the_release_module_only_the_assembly_compiles_the_pdf` holds that remainder.
///
/// An exporter outside the release module cannot call the compile, even holding a proof. The
/// example passes the arguments the compile asks for, so the only error it can hit is the
/// function's privacy (E0603); were the function made public again, the example would compile
/// and this test would fail:
///
/// ```compile_fail,E0603
/// use camerata_server::release_gate::ReleaseAssembly;
///
/// async fn an_exporter_outside_the_release_module(release: &ReleaseAssembly, data_json: &str) {
///     let _pdf = camerata_server::report_export::compile_pdf_from_data(release, data_json).await;
/// }
/// ```
///
/// Nor can it make the proof the compile asks for (field privacy is the same rule for a sibling
/// module of the crate as for another crate):
///
/// ```compile_fail,E0451
/// let _proof = camerata_server::release_gate::ReleaseAssembly { _sealed: () };
/// ```
pub struct ReleaseAssembly {
    _sealed: (),
}

impl ReleaseAssembly {
    /// A proof for a unit test that compiles a PDF on its own (a planted or hand-built
    /// `data.json`). `cfg(test)`: it exists only in this crate's own test build, so no production
    /// build, and no other crate, can call it.
    #[cfg(test)]
    pub(crate) fn for_tests() -> Self {
        Self { _sealed: () }
    }
}

/// The PDF of a `data.json` with no release gate, for the test wrapper
/// `report_export::compile_pdf` only. It exists in test builds only (`cfg(test)` or the
/// `test-support` feature), so no production build has it, and it builds its proof here, where
/// the field is visible, rather than handing a proof out. A source scan pins that only
/// `compile_pdf` calls it.
#[cfg(any(test, feature = "test-support"))]
pub(crate) async fn compile_without_the_gate(data_json: &str) -> anyhow::Result<Vec<u8>> {
    let proof = ReleaseAssembly { _sealed: () };
    crate::report_export::compile_pdf_from_data(&proof, data_json).await
}

/// THE assembly: `build_report_json`, `render_data_json`, `compile_pdf_from_data`,
/// `build_workbook`, `build_findings_export`, the CSV and JSON datasets, `export_provenance`
/// and `product_export_readme`, in that order, over one [`ReviewedReport`]: the sealed report
/// with the reviewer's decisions, edits, additions, merges and splits applied
/// ([`crate::report_export::apply_overlay`]). Every artifact reads that one value and nothing
/// else, so a caller cannot skip the overlay. A caller that holds no stores (the headless
/// `camerata inspect`, the sample generator) builds the value with
/// [`ReviewedReport::unreviewed`].
///
/// Errors carry the same plain-language messages the HTTP route has always returned (a missing
/// Typst names the fix), so callers surface `e.to_string()` unchanged.
pub async fn build_product_package(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    options: &ReportOptions,
) -> anyhow::Result<ProductPackage> {
    let stem = crate::report_filename_stem_for(reviewed.report(), &options.project_title);
    build_product_package_with_stem(reviewed, corpus, options, &stem).await
}

/// [`build_product_package`], and `progress` hears how far it is, here and through [`release`].
pub async fn build_product_package_telling(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    options: &ReportOptions,
    progress: &Progress,
) -> anyhow::Result<ProductPackage> {
    let stem = crate::report_filename_stem_for(reviewed.report(), &options.project_title);
    assemble_checked_and_compile(reviewed, corpus, options, &stem, progress).await
}

/// [`build_product_package`] under an explicit filename stem (the sample generator ships
/// `camerata-sample-audit`). The stem is the only difference; the assembly is the same code.
pub async fn build_product_package_with_stem(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    options: &ReportOptions,
    stem: &str,
) -> anyhow::Result<ProductPackage> {
    assemble_checked_and_compile(reviewed, corpus, options, stem, &Progress::none()).await
}

async fn assemble_checked_and_compile(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    options: &ReportOptions,
    stem: &str,
    progress: &Progress,
) -> anyhow::Result<ProductPackage> {
    let mut package = crate::export_progress::beside_the_runtime(|| {
        assemble_checked_report(reviewed, corpus, options, stem, progress)
    })?;
    // Everything but the PDF, then every check that needs no Typst (the secrets in every file,
    // the held rows, the counts, the marking, the row parity), then the compile. The refusal is
    // the whole list at once, the same 422 `release` gives, so a package that is held and also
    // leaks a secret names both. A refusal comes before Typst is given anything: a value that
    // would be refused is never written to disk, let alone compiled.
    let refused = crate::export_progress::beside_the_runtime(|| held_refusal(&package))?;
    if let Some(failure) = refused {
        return Err(ReleaseError::Blocked(failure).into());
    }
    progress.at(ExportStep::MakingPdf, 0, 0);
    // Only this module can build the proof the compile asks for ([`ReleaseAssembly`]).
    let release = ReleaseAssembly { _sealed: () };
    package.pdf = crate::report_export::compile_pdf_from_data(&release, &package.data_json).await?;
    Ok(package)
}

/// The package of a report that may have one, without its PDF and before the gate has read it.
fn assemble_checked_report(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    options: &ReportOptions,
    stem: &str,
    progress: &Progress,
) -> anyhow::Result<ProductPackage> {
    progress.at(ExportStep::WritingFiles, 0, 0);
    // Every member reads one copy with a saved run's old sentences in today's words (PR 1123:
    // exporting an earlier inspection is a bar step, A10).
    let reviewed = &reviewed.in_todays_words();
    let report = reviewed.report();
    // #628: no package from an inspection whose rule corpus did not load in full (a rule file
    // that did not parse, or no corpus folder). Its rules are short of the rules that did not
    // load, so a row one of them raises to critical at export would ship as an ordinary row.
    // Checked here as well as where the rules are read, so every caller of the gate (the app's
    // routes, `camerata inspect`, a recheck) refuses, naming the file.
    crate::run_store::rule_snapshot::refuse_unloaded_rules(report)?;
    // Confidentiality (2026-10-24 decision): no package without a client name to mark it
    // with. Checked first, before anything is built or compiled. Callers surface the error's
    // message unchanged (it is a `report_export::ClientNameRequired`).
    crate::report_export::require_client_name(options)?;
    // And no package for a report that covers fewer repos than the project holds.
    crate::report_export::require_all_repos(report, options)?;
    // And no client package for a run that did not run to completion.
    crate::report_export::require_complete_run(report, options)?;
    // And no package that cannot be dated (#780): the inspection date is read from the report,
    // never from the clock at export time.
    require_inspection_date(report)?;
    // A repository outside GitHub reads by its own name in every file. Changed after the checks
    // above, which compare the report with the project by the full name.
    let named = reviewed.with_client_repo_names(options)?;
    let (reviewed, options) = named
        .as_ref()
        .map_or((reviewed, options), |(reviewed, options)| {
            (reviewed, options)
        });
    // The counts are worked out ONCE here and handed to the report builder by reference.
    let counts = crate::report_export::report_counts(reviewed, corpus, options);
    let report_json =
        crate::report_export::build_report_json_with_counts(reviewed, corpus, options, &counts);
    let data_json = crate::report_export::render_data_json(&report_json)?;
    // The package carries no PDF yet; it is never returned to a caller of the gate without one.
    let mut package = assemble_package(
        reviewed,
        corpus,
        options,
        stem,
        (report_json, data_json, Vec::new()),
    )?;
    package.progress = progress.clone();
    Ok(package)
}

/// The PDF of the inspection after the fixes (#394). Its checks are its own
/// ([`crate::reinspection::after_fixes::gate`]): only they make a [`CheckedPage`], and they read
/// the finished PDF again before it is handed out.
///
/// [`CheckedPage`]: crate::reinspection::after_fixes::gate::CheckedPage
pub(crate) async fn compile_after_fixes(
    page: &crate::reinspection::after_fixes::gate::CheckedPage,
) -> anyhow::Result<Vec<u8>> {
    let release = ReleaseAssembly { _sealed: () };
    crate::report_export::compile_after_fixes_pdf(&release, page.data()).await
}

/// Why a package could not be dated (#780). Its `Display` is the plain sentence the operator
/// sees (the 422 body's `message`, the command line's error).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectionDateUnreadable(pub String);

impl std::fmt::Display for InspectionDateUnreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for InspectionDateUnreadable {}

/// The export-time check of the inspection date (#780): every surface of the package dates the
/// inspection by [`crate::report_export::scan_instant`], the start saved with the run (or, for a
/// report saved before that, the time the report always stated). A report it cannot date is
/// refused with a plain sentence that names the problem, so no package is ever dated by the clock
/// at export time.
pub fn require_inspection_date(
    report: &crate::onboard::ScanReport,
) -> Result<(), InspectionDateUnreadable> {
    if crate::report_export::scan_instant(&report.provenance).is_some() {
        return Ok(());
    }
    Err(InspectionDateUnreadable(
        match &report.provenance.inspection_started_at {
            Some(saved) => format!(
                "The inspection date saved with this run ({saved:?}) is not a date and time this \
                 build can read, so the package cannot be dated. No package was written."
            ),
            None => "This inspection recorded no start or finish time, so the package cannot be \
                     dated. Run the inspection again. No package was written."
                .to_string(),
        },
    ))
}

/// A stand-in for the PDF while the real one is not compiled yet: it starts the way a PDF does,
/// so the archive checks that read the member's name and first bytes pass over it.
const PRE_COMPILE_PDF: &[u8] = b"%PDF-1.7\n% not compiled yet\n";

/// Every refusal [`release`] would give, worked out before the PDF is compiled: the package is
/// zipped with a stand-in PDF and held to [`gate_report`], the one list `release` uses. Only the
/// PDF's own bytes are not read (an archive pass over them needs the compiled file), so a package
/// this clears is still held to those by `release`. The list is whole: a package that is held and
/// also leaks a secret is refused naming both.
fn held_refusal(package: &ProductPackage) -> Result<Option<GateFailure>, ReleaseError> {
    let bytes = zip_package(package, PRE_COMPILE_PDF)?;
    let report = gate_report(package, &bytes, package.internal);
    Ok((!report.is_clean()).then(|| GateFailure {
        stem: package.stem.clone(),
        report,
    }))
}

/// The rest of the assembly, around an already-compiled PDF. Split out so the gate's own tests
/// can build a real package (real workbook, real datasets, real provenance) with a stand-in
/// PDF when Typst is not installed; production reaches it only through
/// [`build_product_package_with_stem`]. Every artifact is built from the reviewed rows and the
/// reviewer's decisions, and the gate's reviewer-decision checks read the same.
pub(crate) fn assemble_package(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    options: &ReportOptions,
    stem: &str,
    (report_json, data_json, pdf): (AuditReportJson, String, Vec<u8>),
) -> anyhow::Result<ProductPackage> {
    let report = reviewed.report();
    // One moment for every file of the package: the one the cover already carries.
    let options = &ReportOptions {
        package_made_on: report_json.cover.package_made_on.clone(),
        ..options.clone()
    };
    // #488: no package that renders a framework reference the registry does not accept. The
    // rules are the inspection's own snapshot, the ones every surface below reads.
    crate::framework_refs::require_valid_mappings(corpus, crate::corpus_freshness::today_utc())?;
    // Each file is written from the reviewed report alone, so they are written side by side.
    let (xlsx, findings, tables) = side_by_side::three(
        || {
            crate::xlsx_export::build_workbook_with_counts(
                reviewed,
                corpus,
                options,
                &report_json.counts,
            )
        },
        // `json/inspection.json`: the machine-readable sibling of the workbook's "All Findings"
        // sheet, built from the SAME reviewed report/corpus pass (and `report_json`'s cover and
        // executive summary), so it can never disagree with the PDF or the workbook.
        || {
            let mut export = crate::xlsx_export::build_findings_export(
                reviewed,
                corpus,
                &report_json,
                &options.chosen_options,
            );
            export.earlier_inspection.clone_from(&options.earlier);
            let bytes = serde_json::to_vec_pretty(&export);
            (export, bytes)
        },
        // The per-dataset machine-readable tables: the SAME `partition_rows` pass as the workbook
        // and json/inspection.json, so every artifact agrees.
        || crate::xlsx_export::build_table_exports(reviewed, corpus, options),
    );
    let xlsx = xlsx.map_err(|e| anyhow::anyhow!("{e}"))?;
    let (findings_export, findings_json) = findings;
    let mut findings_json =
        findings_json.map_err(|e| anyhow::anyhow!("could not serialize {INSPECTION_JSON}: {e}"))?;
    let mut datasets =
        tables.map_err(|e| anyhow::anyhow!("could not build the machine-readable exports: {e}"))?;
    // The list and number fields beside the prose ones, and a header on every empty CSV. One pass
    // over json/inspection.json and the datasets, so they stay equal to each other.
    crate::machine_files::finish(&mut findings_json, &mut datasets)
        .map_err(|e| anyhow::anyhow!("could not finish the machine-readable exports: {e}"))?;
    // The decisions the report was reviewed with. The gate reads this file, not the records the
    // package was built from, to check that a merge has its decision (design 5.3).
    datasets.push((
        crate::report_export::decisions_file::DECISIONS_FILE.to_string(),
        crate::report_export::decisions_file::decisions_json(reviewed)?,
    ));

    // Commit per repo, the corpus digest and the rules-last-reviewed date all come from the one
    // sanctioned provenance bridge (`client_provenance`).
    let mut provenance =
        crate::client_provenance::export_provenance(report, &report_json.cover, corpus);
    // The models are what the scan recorded as having run, never what was configured.
    provenance.model = options
        .model
        .clone()
        .map(|m| m.with_models_from(&report.provenance));
    provenance.earlier.clone_from(&options.earlier);
    let client = crate::report_export::clean_client_name(&options.client_name);
    provenance.client_name = (!client.is_empty()).then_some(client);
    provenance.made_by = crate::report_export::made_by(options);
    // A new report version's seal is the operator's (#646): an internal package only.
    if options.internal {
        provenance.replaces_report_seal = report
            .ledger
            .rerun()
            .and_then(|r| r.version.as_ref())
            .map(|v| v.replaces_seal.clone());
    }
    let mut readme = crate::product_export_readme(stem, &provenance, options.internal);
    // The tickets file of a report with no review tree is its header alone; the README says why.
    if !crate::xlsx_export::no_tree_note(reviewed).is_empty() {
        let paragraph_end = crate::tickets_paragraph_end();
        let no_tree_sentence = format!(
            "  This report has no review tree, so the file has its header and no tickets;\n  \
             every place is on the {} sheet.\n",
            crate::xlsx_export::vocabulary::ALL_PROBLEMS
        );
        if let Some(at) = readme.find(&paragraph_end) {
            readme.insert_str(at + paragraph_end.len(), &no_tree_sentence);
        }
    }

    // #488: a package that shows framework references says where they are, after the paragraph of
    // json/inspection.json.
    if findings_export.framework_references_note.is_some() {
        let anchor = format!(
            "\n\n{}\n",
            camerata_api_types::package_paths::DECISIONS_JSON
        );
        if let Some(at) = readme.find(&anchor) {
            readme.insert_str(
                at + 2,
                &crate::framework_refs::readme_paragraph(findings_export.framework_items.is_some()),
            );
        }
    }

    let tool_claim_problems = tool_claim::problems(report, &report_json);
    // What this reads of the files is kept for the gate, which reads the same ones.
    let sweeps = sweeps::Sweeps::default();
    let workbook_name = camerata_api_types::package_paths::workbook_name(stem);
    let rule_claim_problems = {
        let mut members = vec![sweeps::Member::new(&workbook_name, &xlsx)];
        members.extend(datasets.iter().map(|(n, b)| sweeps::Member::new(n, b)));
        let _reading = reading::Pass::over(&members.iter().collect::<Vec<_>>(), &sweeps.readings);
        rule_claim::problems(report, &report_json, &datasets, &xlsx, &workbook_name)
    };
    // Outside review item 2: read before the findings export moves into the package.
    let critical_or_unsure_without_decision = needs_decision::critical_or_unsure_without_decision(
        &report.findings,
        reviewed,
        &findings_export.shown_major_site_ids(),
    );

    Ok(ProductPackage {
        stem: stem.to_string(),
        report_json,
        data_json,
        pdf,
        xlsx,
        findings_export,
        findings_json,
        datasets,
        readme,
        provenance,
        undecided_unverified_evidence: evidence::unverified_without_decision(
            &report.findings,
            reviewed,
        ),
        unsynced_reviewer_changes: {
            // A check saved in part is work the store does not hold in full either.
            let mut problems = unsynced::problems(&report.findings, &options.unsynced_changes);
            problems.extend(checks_check::unfinished(reviewed));
            problems
        },
        restored_without_decision: held::restored_without_decision(&report.findings, reviewed),
        split_out_without_decision: held::split_out_without_decision(&report.findings, reviewed),
        split_rules_without_decision: split_rules::problems(reviewed),
        engine_check_no_without_correction: engine_check::problems(
            &report.findings,
            &report.discarded,
            reviewed,
        ),
        undecided_junk_content: junk::junk_without_decision(&report.findings, reviewed),
        tool_claim_problems,
        rule_claim_problems,
        own_fixes: fix_heading::own_fixes(report),
        critical_or_unsure_without_decision,
        severity_not_as_shown: severity_as_shown::problems(&report.findings, corpus),
        operator_roots: operator_paths::roots(&options.operator_roots),
        progress: Progress::none(),
        accepted_texts: reviewed.client_texts().accepted(),
        internal: options.internal,
        key_values: report.ledger.key_values().clone(),
        sweeps,
    })
}

/// A package that cleared release: the zip a client may receive, and the gate's record that it
/// ran. Its problems are warnings only ([`GateReport::warnings`]).
#[derive(Debug)]
pub struct ReleasedZip {
    pub stem: String,
    pub bytes: Vec<u8>,
    pub report: GateReport,
}

impl ReleasedZip {
    /// What to remember about this package on the inspection it was made from: when, the
    /// SHA-256 of the exact bytes delivered, and the manifest inside them (file names and
    /// hashes), so the package can be proven later without the zip. A manifest that cannot be
    /// read back is recorded as `null` rather than failing the export: the hash still proves
    /// the bytes.
    pub fn package_record(&self) -> crate::inspections::PackageRecord {
        use sha2::{Digest, Sha256};
        let zip_sha256: String = Sha256::digest(&self.bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let manifest_json = zip::ZipArchive::new(std::io::Cursor::new(&self.bytes))
            .ok()
            .and_then(|mut zip| serde_json::from_reader(zip.by_name(MANIFEST_JSON).ok()?).ok())
            .unwrap_or(serde_json::Value::Null);
        crate::inspections::PackageRecord {
            generated_at: crate::client_source::records::now_rfc3339(),
            zip_sha256,
            manifest_json,
        }
    }
}

/// Why [`release`] produced no zip.
#[derive(Debug)]
pub enum ReleaseError {
    /// The archive could not be assembled (an I/O error writing the in-memory zip).
    Assembly(String),
    /// The gate refused the package. Nothing was returned.
    Blocked(GateFailure),
}

impl std::fmt::Display for ReleaseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReleaseError::Assembly(e) => {
                write!(f, "could not assemble the product export zip: {e}")
            }
            ReleaseError::Blocked(failure) => write!(f, "{failure}"),
        }
    }
}

impl std::error::Error for ReleaseError {}

/// The gate's refusal, when `error` (from [`build_product_package`]) is one. The assembly runs the
/// secrets check over the PDF's data before the PDF is compiled, so a refusal can surface there
/// as well as from [`release`]; callers map it to the same blocked response.
pub fn gate_failure_of(error: &anyhow::Error) -> Option<&GateFailure> {
    match error.downcast_ref::<ReleaseError>() {
        Some(ReleaseError::Blocked(failure)) => Some(failure),
        _ => None,
    }
}

/// Run every gate check over an EXISTING zip (the acceptance run and `camerata release-gate`):
/// secrets over every text member, every workbook cell and string, and `pdf_text` when the
/// caller extracted it; the dataset set; CSV against JSON; the manifest; the provenance. It
/// cannot run row parity (that needs the in-memory rows), so that check is absent from the
/// report.
///
/// The operator path check runs with no clone roots, which is fine for a re-audit of a finished
/// package: a standalone audit is not handed the run's repo folders, so it checks the package
/// against the folders known from the environment (the home folder, the state and data folders,
/// the scan copy folder and the temp folder).
pub fn audit_zip(zip_bytes: &[u8], pdf_text: Option<&str>) -> GateReport {
    let sweeps = sweeps::Sweeps::default();
    let archive = sweeps::ReadArchive::read(zip_bytes, pdf_text.is_some());
    let members = sweeps::members_of(&archive);
    let _reading = reading::Pass::over(&members.iter().collect::<Vec<_>>(), &sweeps.readings);
    let roots = operator_paths::roots(&[]);
    audit_zip_with(
        &archive,
        &members,
        pdf_text,
        false,
        true,
        &roots,
        &[],
        &sweeps,
    )
    .run(|_, _| {})
}

/// [`audit_zip`], optionally letting a package that records an incomplete run through (the
/// internal export of such a run; nothing else passes it).
///
/// `archive_content` is whether the junk-content check reads the archive's `json/inspection.json`. A
/// standalone audit has no reviewer decisions, so every junk row is a problem there. [`release`]
/// holds the rows and checks their decisions itself ([`junk::junk_without_decision`]) and passes
/// `false`, so a junk row a reviewer has decided is not refused a second time.
///
/// `accepted_texts` are the texts the wording check reports no word in; a standalone audit knows
/// none. `sweeps` holds what earlier passes over the same package found ([`sweeps`]).
#[allow(clippy::too_many_arguments)]
fn audit_zip_with<'a>(
    archive: &'a Result<sweeps::ReadArchive, String>,
    members: &'a [sweeps::Member<'a>],
    pdf_text: Option<&'a str>,
    allow_incomplete: bool,
    archive_content: bool,
    operator_roots: &'a [String],
    accepted_texts: &'a [String],
    sweeps: &'a sweeps::Sweeps,
) -> Checks<'a> {
    audit_zip_with_home(
        archive,
        members,
        pdf_text,
        allow_incomplete,
        archive_content,
        operator_roots,
        accepted_texts,
        dirs::home_dir().as_deref(),
        sweeps,
    )
}

/// [`audit_zip_with`] with the home folder given, so a test can hold the case where it is unknown.
#[allow(clippy::too_many_arguments)]
fn audit_zip_with_home<'a>(
    archive: &'a Result<sweeps::ReadArchive, String>,
    members: &'a [sweeps::Member<'a>],
    pdf_text: Option<&'a str>,
    allow_incomplete: bool,
    archive_content: bool,
    operator_roots: &'a [String],
    accepted_texts: &'a [String],
    home: Option<&std::path::Path>,
    sweeps: &'a sweeps::Sweeps,
) -> Checks<'a> {
    let mut checks = Checks::default();
    let archive = match archive {
        Ok(archive) => archive,
        Err(e) => {
            checks.add(CheckId::DatasetSet, move || {
                vec![Problem::new("(package)", "archive", e.as_str(), None)]
            });
            return checks;
        }
    };
    let entries = archive.entries();
    let pdf_pages = &archive.pdf_pages;
    checks.add(CheckId::Secrets, move || {
        archive_secret_problems(members, pdf_text, pdf_pages, sweeps)
    });
    // The operator's own review package (internal) carries engine notes, discarded rows and review
    // flags; it is not a client file, so the text-style check is a client-package check.
    checks.add(CheckId::ClientTextStyle, move || {
        if allow_incomplete {
            Vec::new()
        } else {
            let documents: Vec<&[u8]> = entries
                .get(INSPECTION_JSON)
                .map(Vec::as_slice)
                .into_iter()
                .collect();
            let names = text_style::client_paths(&documents);
            text_style::archive_problems(members, pdf_text, pdf_pages, &names, sweeps)
        }
    });
    checks.add(CheckId::FrameworkClaimWords, move || {
        if allow_incomplete {
            Vec::new()
        } else {
            framework_claims::archive_problems(
                members,
                pdf_text,
                pdf_pages,
                &framework_claims::ClaimContext::for_archive(entries).accepting(accepted_texts),
                sweeps,
            )
        }
    });
    // The rewrite advisory is never in any zip, internal included, so this check holds both.
    checks.add(CheckId::InternalNotes, move || {
        operator_only::archive_problems(members, pdf_text, pdf_pages, sweeps)
    });
    // Held for every package, internal included: no export names a folder of the machine that made
    // it.
    checks.add(CheckId::OperatorPaths, move || {
        operator_paths::archive_problems(members, pdf_text, pdf_pages, operator_roots, sweeps)
    });
    let home_problems = operator_paths::home_problems(home);
    checks.add(CheckId::OperatorPaths, move || home_problems);
    checks.add(CheckId::DatasetSet, move || dataset_set_problems(entries));
    checks.add(CheckId::DatasetParity, move || {
        dataset_parity_problems(entries)
    });
    checks.add(CheckId::DatasetParity, move || {
        csv_formula_problems(entries)
    });
    checks.add(CheckId::Counts, move || {
        count_reconciliation_problems(entries)
    });
    // One fix per row, and one row per place: the same check, so the README's list is unchanged.
    checks.add(CheckId::FixParity, move || fix_archive_problems(entries));
    checks.add(CheckId::FixParity, move || place_archive_problems(entries));
    checks.add(CheckId::FixParity, move || {
        merged_rule_fix_problems(entries)
    });
    checks.add(CheckId::FrameworkReferenceParity, move || {
        framework_refs_check::archive_problems(entries)
    });
    // #490: the package by framework item, recomputed from the same files.
    checks.add(CheckId::FrameworkReferenceParity, move || {
        framework_items_check::archive_problems(entries, pdf_text, pdf_pages)
    });
    checks.add(CheckId::Content, move || {
        if archive_content {
            content_problems(entries)
        } else {
            Vec::new()
        }
    });
    checks.add(CheckId::Marking, move || marking_problems(entries));
    checks.add(CheckId::Manifest, move || verify_manifest(entries));
    if !allow_incomplete {
        checks.add(CheckId::Manifest, move || incomplete_run_problems(entries));
        checks.add(CheckId::Manifest, move || cli_stage_problems(entries));
    }
    checks.add(CheckId::Provenance, move || {
        provenance_problems(entries, allow_incomplete)
    });
    // A merge with no decision behind it, or a group decision missing a site's record, is a
    // structural defect whoever receives the package, so it is checked for an internal package
    // too. Read from the package's own json/decisions.json.
    checks.add(CheckId::MergedWithoutDecision, move || {
        held::merged_without_decision_in_archive(entries)
    });
    checks
}

/// The check that a package does not record an inspection that failed to run to completion: such
/// a package is for the operator's own review, never for a client. Reads the manifest's
/// `inspection.run_incomplete` flag, the README's INTERNAL INCOMPLETE line and the marking in
/// `json/inspection.json`, none of which a complete run carries, so a package edited to drop one of them
/// is still refused.
fn incomplete_run_problems(entries: &std::collections::BTreeMap<String, Vec<u8>>) -> Vec<Problem> {
    let mut problems = Vec::new();
    let refusal = |file: &str, reasons: &str| {
        Problem::new(
            file,
            "run complete",
            format!(
                "this package records an inspection that did not run to completion, so it is not \
                 for a client ({reasons})"
            ),
            None,
        )
    };
    let json_of = |name: &str| entries.get(name).and_then(|b| reading::json_of(b).ok());
    if let Some(manifest) = json_of(MANIFEST_JSON) {
        if manifest["inspection"]["run_incomplete"].as_bool() == Some(true) {
            let reasons = manifest["inspection"]["incomplete_reasons"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str())
                        .collect::<Vec<_>>()
                        .join("; ")
                })
                .unwrap_or_default();
            problems.push(refusal(MANIFEST_JSON, &reasons));
        }
    }
    if let Some(readme) = entries
        .get(README_TXT)
        .and_then(|b| std::str::from_utf8(b).ok())
    {
        if readme.contains(crate::INTERNAL_INCOMPLETE_README_LINE) {
            problems.push(refusal(README_TXT, "the README says INTERNAL INCOMPLETE"));
        }
    }
    if let Some(findings) = json_of(INSPECTION_JSON) {
        if let Some(marking) = findings["provenance"]["internal_incomplete"].as_str() {
            problems.push(refusal(INSPECTION_JSON, marking));
        }
    }
    problems
}

/// The client lock over the run's model stages (#584, PO ruling 2026-12-01): client projects
/// run on the Anthropic API alone, so a client package never lists a stage that ran through the
/// Claude CLI. One that would records a run that broke the lock: it is refused and the line is
/// never printed for a client. Only an internal package may carry such a stage. Reads the stage
/// list in `json/inspection.json` (`provenance.model_stages`), the same list the PDF and the
/// workbook print.
fn cli_stage_problems(entries: &std::collections::BTreeMap<String, Vec<u8>>) -> Vec<Problem> {
    let Some(findings) = entries
        .get(INSPECTION_JSON)
        .and_then(|b| reading::json_of(b).ok())
    else {
        return Vec::new();
    };
    let stages = findings["provenance"]["model_stages"]["stages"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    stages
        .iter()
        .enumerate()
        .filter(|(_, s)| s["cli"].as_bool() == Some(true))
        .map(|(i, s)| {
            Problem::new(
                INSPECTION_JSON,
                format!("provenance.model_stages.stages[{i}]"),
                format!(
                    "the {} stage ran through the Claude CLI; a client engagement runs on the \
                     Anthropic API alone (client lock), so this package is not for a client",
                    s["label"].as_str().unwrap_or("unnamed")
                ),
                None,
            )
        })
        .collect()
}

/// The secrets check over every archive member, by kind, and over the member NAMES, each read once
/// per package ([`sweeps`]).
fn archive_secret_problems(
    members: &[sweeps::Member<'_>],
    pdf_text: Option<&str>,
    pdf_pages: &std::collections::BTreeMap<String, text_style::PdfText>,
    sweeps: &sweeps::Sweeps,
) -> Vec<Problem> {
    members
        .iter()
        .flat_map(|member| {
            sweeps.of(sweeps::Sweep::Secrets, member, "", || {
                member_secret_problems(member.name, member.bytes, pdf_text, pdf_pages)
            })
        })
        .collect()
}

/// The secrets check over one archive member, by kind, and over its name.
fn member_secret_problems(
    name: &str,
    bytes: &[u8],
    pdf_text: Option<&str>,
    pdf_pages: &std::collections::BTreeMap<String, text_style::PdfText>,
) -> Vec<Problem> {
    let mut problems = secrets::text_problems("(archive member name)", name);
    problems.extend(if name.ends_with(".xlsx") {
        secrets::xlsx_problems(name, bytes)
    } else if name.ends_with(".json") {
        secrets::json_bytes_problems(name, bytes)
    } else if name.ends_with(".csv") {
        secrets::csv_problems(name, bytes)
    } else if name.ends_with(".pdf") {
        // The text a reader of the compiled PDF sees: the caller's own extraction, or this
        // pass's reading of the member. `data.json` is checked too, but it is not the PDF.
        match (pdf_text, pdf_pages.get(name)) {
            (Some(text), _) => secrets::pdf_text_problems(name, text),
            (None, Some(text_style::PdfText::Pages(pages))) => {
                secrets::pdf_text_problems(name, &pages.join("\n"))
            }
            (None, Some(text_style::PdfText::Unreadable(why))) => vec![Problem::new(
                name,
                "PDF text",
                format!(
                    "the PDF's text could not be read, so it could not be checked for \
                     secrets ({why})"
                ),
                None,
            )],
            (None, _) => Vec::new(),
        }
    } else {
        secrets::text_problems(name, &String::from_utf8_lossy(bytes))
    });
    problems
}

/// The content check (D1) over an archive alone: no row in `json/inspection.json` is real junk
/// ([`crate::junk_finding::JunkReason`]). A placeholder title or rule id, a row with no evidence
/// and no explanation, an empty explanation, the model's own refusal or chat reply, an
/// untranslated JSON fragment, or the verdict "discard this finding" makes the package unfit to
/// ship. Wording judgments are not problems. The same test removes such a row at scan parsing
/// and after calibration, so this check only fires if a row got past both.
///
/// Used by a standalone audit of a zip ([`audit_zip`]), which has no reviewer decisions. The
/// release path holds junk rows by decision instead ([`junk::junk_without_decision`]).
fn content_problems(entries: &std::collections::BTreeMap<String, Vec<u8>>) -> Vec<Problem> {
    let Some(bytes) = entries.get(INSPECTION_JSON) else {
        // The dataset-set check reports the missing file.
        return Vec::new();
    };
    let Ok(doc) = reading::json_of(bytes) else {
        return Vec::new();
    };
    let text = |row: &serde_json::Value, key: &str| row[key].as_str().unwrap_or("").to_string();
    doc["findings"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .enumerate()
                .filter_map(|(i, row)| {
                    let rule_id = text(row, "rule_id");
                    crate::junk_finding::row_problem(
                        &rule_id,
                        &text(row, "headline"),
                        &text(row, "snippet"),
                        &text(row, "detail"),
                    )
                    .map(|why| {
                        Problem::new(
                            INSPECTION_JSON,
                            format!("findings[{i}]"),
                            format!("a finding the model invented is junk: {why}"),
                            Some(rule_id),
                        )
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The README against the manifest. An INTERNAL package's README carries the provenance lines and
/// they must equal the manifest's; a CLIENT package's README carries none of them (the models, the
/// corpus hash, the engine commit and the release checks are the operator's, in `manifest.json`).
fn provenance_problems(
    entries: &std::collections::BTreeMap<String, Vec<u8>>,
    internal: bool,
) -> Vec<Problem> {
    let (Some(readme), Some(manifest)) = (entries.get(README_TXT), entries.get(MANIFEST_JSON))
    else {
        // The dataset-set check reports the missing file.
        return Vec::new();
    };
    match reading::json_of(manifest) {
        Ok(manifest) if internal => {
            verify_readme_provenance(&String::from_utf8_lossy(readme), &manifest)
        }
        Ok(_) => client_readme_problems(&String::from_utf8_lossy(readme)),
        Err(_) => vec![Problem::new(
            MANIFEST_JSON,
            "manifest",
            concat!(camerata_api_types::pkg_manifest_json!(), " does not parse"),
            None,
        )],
    }
}

/// The secrets check over the PDF's data: `data.json` is the only data the Typst template reads,
/// so every client-visible dynamic string in the PDF is in it.
fn pdf_data_problems(data_json: &str) -> Vec<Problem> {
    secrets::json_bytes_problems(PDF_DATA, data_json.as_bytes())
}

/// What a problem in the PDF's data names as its file.
const PDF_DATA: &str = "PDF data (data.json)";

/// Zip the package and run every check over the archive it produced. This is the ONLY function
/// the real exporters call to obtain zip bytes: `Ok` only when every check passed, and on
/// failure no bytes are returned.
pub fn release(package: ProductPackage) -> Result<ReleasedZip, ReleaseError> {
    release_checked(package, false)
}

/// [`release`] for an INTERNAL package: one marked for the operator's own review, which may
/// record a run that did not complete. Everything else is checked exactly as for a client; a
/// package that is not internal is refused if it records an incomplete run, so this cannot be
/// used to put one in front of a client.
pub fn release_internal(package: ProductPackage) -> Result<ReleasedZip, ReleaseError> {
    release_checked(package, true)
}

fn zip_package(package: &ProductPackage, pdf: &[u8]) -> Result<Vec<u8>, ReleaseError> {
    crate::build_product_zip(
        &package.stem,
        pdf,
        &package.xlsx,
        &package.findings_json,
        &package.readme,
        &package.datasets,
        &package.provenance,
    )
    .map_err(|e| ReleaseError::Assembly(e.to_string()))
}

fn release_checked(
    package: ProductPackage,
    internal_ok: bool,
) -> Result<ReleasedZip, ReleaseError> {
    let allow_incomplete = internal_ok && package.internal;
    let bytes = zip_package(&package, &package.pdf)?;
    let report = gate_report(&package, &bytes, allow_incomplete);

    if report.is_clean() {
        Ok(ReleasedZip {
            stem: package.stem,
            bytes,
            report,
        })
    } else {
        Err(ReleaseError::Blocked(GateFailure {
            stem: package.stem,
            report,
        }))
    }
}

/// Every check over the zip `bytes` of `package`, and over the package's own rows: the archive
/// pass ([`audit_zip_with`]), the secrets check over the PDF's data, the counts, the marking and
/// the row parity, and the rows held for a reviewer. [`release`] holds the real archive to it, and
/// the assembly holds a stand-in-PDF archive to the same function before it compiles
/// ([`held_refusal`]), so the two can never disagree about a check.
fn gate_report(package: &ProductPackage, bytes: &[u8], allow_incomplete: bool) -> GateReport {
    let sweeps = &package.sweeps;
    let archive = &sweeps::ReadArchive::read(bytes, false);
    let members = &sweeps::members_of(archive);
    let data = &sweeps::Member::new(PDF_DATA, package.data_json.as_bytes());
    // The same bytes as the archive's file, where the package holds them.
    let findings = &sweeps::Member::new(INSPECTION_JSON, &package.findings_json);
    let read: Vec<_> = members.iter().chain([data, findings]).collect();
    let _reading = reading::Pass::over(&read, &sweeps.readings);
    let mut checks = audit_zip_with(
        archive,
        members,
        None,
        allow_incomplete,
        false,
        &package.operator_roots,
        &package.accepted_texts,
        sweeps,
    );
    // An internal package (the operator's own review, never a client's) may carry rows held for a
    // reviewer's decision: each is marked held in its workbook. A client package is refused until
    // every held row has a decision.
    if !allow_incomplete {
        checks.add(CheckId::Content, move || {
            package.undecided_junk_content.clone()
        });
    }
    checks.add(CheckId::Content, move || {
        package.tool_claim_problems.clone()
    });
    checks.add(CheckId::Content, move || {
        package.rule_claim_problems.clone()
    });
    if let Ok(archive) = archive {
        checks.add(CheckId::Content, move || {
            fix_heading::problems(archive.entries(), &package.report_json, &package.own_fixes)
        });
        checks.add(CheckId::Provenance, move || {
            crate::reinspection::earlier::naming::problems(
                archive.entries(),
                package.provenance.earlier.as_ref(),
            )
        });
    }
    checks.add(CheckId::Secrets, move || {
        sweeps.of(sweeps::Sweep::Secrets, data, "", || {
            pdf_data_problems(&package.data_json)
        })
    });
    // The PDF's data, for every package: the advisory is never in any zip, internal included.
    checks.add(CheckId::InternalNotes, move || {
        sweeps.of(sweeps::Sweep::OperatorOnly, data, "", || {
            operator_only::text_problems(PDF_DATA, "data.json", &package.data_json)
        })
    });
    checks.add(CheckId::OperatorPaths, move || {
        operator_paths::sweep_problems(data, "data.json", &package.operator_roots, sweeps)
    });
    // The PDF's text is whatever its data and its template make of it; a banned character in the
    // data is caught here before Typst is given anything, and the compiled PDF's own text is read
    // by the archive pass above.
    checks.add(CheckId::ClientTextStyle, move || {
        if allow_incomplete {
            Vec::new()
        } else {
            let names = text_style::client_paths(&[
                package.findings_json.as_slice(),
                package.data_json.as_bytes(),
            ]);
            sweeps.of(sweeps::Sweep::TextStyle, data, &names.as_text(), || {
                text_style::json_bytes_problems(PDF_DATA, package.data_json.as_bytes(), &names)
            })
        }
    });
    checks.add(CheckId::FrameworkClaimWords, move || {
        if allow_incomplete {
            Vec::new()
        } else {
            framework_claims::sweep_pdf_data(
                data,
                &package.data_json,
                &framework_claims::owned_names_of(&[
                    package.findings_json.as_slice(),
                    package.data_json.as_bytes(),
                ]),
                &package.accepted_texts,
                sweeps,
            )
        }
    });
    // The archive pass above held the workbook and the CSV to the JSON rows, and the sheet
    // footers to each other; this pass also holds the PDF's rows, cover summary and
    // confidentiality line to them.
    if let Err(e) = archive {
        // The value-aware seal sweep cannot read the package, so it refuses on its own account
        // (the dataset set check refuses too; the sweep does not lean on it).
        checks.add(
            CheckId::Secrets,
            move || vec![Problem::new(
                "(package)",
                "key values",
                format!("the package cannot be read, so it cannot be checked for the key values the secret search found: {e}"),
                None,
            )],
        );
    }
    if let Ok(archive) = archive {
        let entries = archive.entries();
        // The value-aware seal sweep (#924): every member and the PDF's data, held to the key
        // values the run's secret search found. Internal packages too: a key is a key.
        checks.add(CheckId::Secrets, move || {
            key_values::package_problems(
                &package.key_values,
                members,
                &archive.pdf_pages,
                data,
                sweeps,
            )
        });
        // #490: the PDF's framework items paragraph, before the PDF is compiled.
        checks.add(CheckId::FrameworkReferenceParity, move || {
            framework_items_check::pdf_data_problems(entries, &package.data_json)
        });
        checks.add(CheckId::Counts, move || {
            pdf_count_reconciliation_problems(entries, &package.report_json)
        });
        // Every printed number held to an independent recount of the files in the package
        // (single counts, design 5.7): a package whose numbers differ is refused.
        checks.add(CheckId::Counts, move || {
            counts_problems(entries, &package.report_json)
        });
        checks.add(CheckId::Marking, move || {
            pdf_marking_problems(entries, &package.report_json.confidentiality.line)
        });
        // The report version and both dates: the cover's data against the manifest (#720). The
        // README's are held to the manifest by the provenance check of an internal package.
        checks.add(CheckId::Provenance, move || {
            cover_version_problems(&package.data_json, entries.get(MANIFEST_JSON))
        });
    }
    checks.add(CheckId::RowParity, move || {
        row_parity(&package.report_json, &package.findings_export)
    });
    checks.add(CheckId::FixParity, move || {
        fix_report_problems(&package.report_json, &package.findings_export)
    });
    checks.add(CheckId::EvidenceUnverified, move || {
        if allow_incomplete {
            Vec::new()
        } else {
            package.undecided_unverified_evidence.clone()
        }
    });
    checks.add(CheckId::RestoredWithoutDecision, move || {
        if allow_incomplete {
            Vec::new()
        } else {
            package.restored_without_decision.clone()
        }
    });
    checks.add(CheckId::SplitOutWithoutDecision, move || {
        if allow_incomplete {
            Vec::new()
        } else {
            package.split_out_without_decision.clone()
        }
    });
    checks.add(CheckId::EngineCheckNoWithoutCorrection, move || {
        if allow_incomplete {
            Vec::new()
        } else {
            package.engine_check_no_without_correction.clone()
        }
    });
    checks.add(CheckId::CriticalOrUnsureWithoutDecision, move || {
        if allow_incomplete {
            Vec::new()
        } else {
            package.critical_or_unsure_without_decision.clone()
        }
    });
    checks.add(CheckId::SeverityAsShown, move || {
        if allow_incomplete {
            Vec::new()
        } else {
            package.severity_not_as_shown.clone()
        }
    });
    checks.add(CheckId::SplitRuleWithoutDecision, move || {
        if allow_incomplete {
            Vec::new()
        } else {
            package.split_rules_without_decision.clone()
        }
    });
    checks.add(CheckId::UnsyncedReviewerChanges, move || {
        package.unsynced_reviewer_changes.clone()
    });
    checks.run(|done, of| package.progress.checked(package.pdf.is_empty(), done, of))
}

/// The PDF-only route's gate: the secrets check over `data.json` alone (that route ships no zip,
/// so there is no archive to check).
///
/// The operator path check runs with no clone roots, which is fine for a re-audit of a finished
/// package: it checks `data.json` against the folders known from the environment, not the repo
/// clone folders of the run.
pub fn check_pdf_data(stem: &str, data_json: &str) -> Result<(), GateFailure> {
    let mut report = GateReport::default();
    report.record(CheckId::Secrets, pdf_data_problems(data_json));
    report.record(
        CheckId::ClientTextStyle,
        text_style::json_bytes_problems(
            PDF_DATA,
            data_json.as_bytes(),
            &text_style::client_paths(&[data_json.as_bytes()]),
        ),
    );
    report.record(
        CheckId::FrameworkClaimWords,
        framework_claims::pdf_data_problems(
            data_json,
            &framework_claims::owned_names_of(&[data_json.as_bytes()]),
        ),
    );
    report.record(
        CheckId::InternalNotes,
        operator_only::text_problems(PDF_DATA, "data.json", data_json),
    );
    report.record(
        CheckId::OperatorPaths,
        operator_paths::text_problems(
            PDF_DATA,
            "data.json",
            data_json,
            &operator_paths::roots(&[]),
        ),
    );
    report.record(
        CheckId::OperatorPaths,
        operator_paths::home_problems(dirs::home_dir().as_deref()),
    );
    if report.is_clean() {
        Ok(())
    } else {
        Err(GateFailure {
            stem: stem.to_string(),
            report,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
mod checks_tests;
#[cfg(test)]
mod package_fixes_tests;

#[cfg(test)]
mod package_layout_tests;

#[cfg(test)]
mod panel_names_tests;

#[cfg(test)]
mod triage_log_tests;

#[cfg(test)]
mod key_values_tests;

#[cfg(test)]
mod run_complete_tests;

#[cfg(test)]
mod incomplete_marking_tests;

#[cfg(test)]
mod unsynced_tests;

#[cfg(test)]
mod pdf_route_tests;

#[cfg(test)]
mod own_grouping_tests;

/// A clean report, for other modules' tests.
#[cfg(test)]
pub(crate) fn test_scan_report() -> crate::onboard::ScanReport {
    tests::scan_report()
}

/// An internal package made from an incomplete run, for other modules' tests.
#[cfg(test)]
pub(crate) fn test_internal_incomplete_package() -> ProductPackage {
    run_complete_tests::internal_incomplete_package()
}

#[cfg(test)]
mod counts_tests;

#[cfg(test)]
mod reviewed_wording_package_tests;

#[cfg(test)]
mod key_terms_diagram_tests;

#[cfg(test)]
mod rule_fit_tests;

#[cfg(test)]
mod tasks_tests;

#[cfg(test)]
mod task_minors_tests;

#[cfg(test)]
mod rule_id_minors_tests;
#[cfg(test)]
mod rule_id_round1_tests;

#[cfg(test)]
mod task_title_tests;

#[cfg(test)]
mod patterns_tests;

#[cfg(test)]
mod text_style_tests;

#[cfg(test)]
mod framework_claims_tests;

#[cfg(test)]
mod evasion_tests;

#[cfg(test)]
mod sweeps_tests;

#[cfg(test)]
mod export_faults_tests;
#[cfg(test)]
pub(crate) mod export_size;
#[cfg(test)]
mod export_speed_tests;

#[cfg(test)]
mod csv_formula_tests;

#[cfg(test)]
mod readme_tests;

#[cfg(test)]
mod machine_files_tests;

#[cfg(test)]
mod pdf_unreadable_tests;

#[cfg(test)]
mod merged_site_tests;

#[cfg(test)]
mod fix_label_tests;

#[cfg(test)]
mod merged_fix_tests;

#[cfg(test)]
mod junk_content_tests;

#[cfg(test)]
mod evidence_tests;

#[cfg(test)]
pub(crate) mod needs_decision_tests;

#[cfg(test)]
mod major_decision_tests;

#[cfg(test)]
mod client_reading_tests;
#[cfg(test)]
mod dependency_claim_tests;
#[cfg(test)]
mod dependency_decision_tests;
#[cfg(test)]
mod fix_heading_tests;
#[cfg(test)]
mod how_checked_tests;
#[cfg(test)]
mod one_report_tests;
#[cfg(test)]
mod recheck_hold_tests;
#[cfg(test)]
mod repo_option_tests;
#[cfg(test)]
mod rule_claim_tests;
#[cfg(test)]
mod rule_facts_tests;
#[cfg(test)]
mod scorecard_tests;
#[cfg(test)]
mod tool_claim_tests;

#[cfg(test)]
mod held_tests;

#[cfg(test)]
mod internal_held_tests;

// The PDF smoke tests that compile a hand-built `data.json` (#281: only this module can).
#[cfg(test)]
mod pdf_text_bypass_tests;

// The guards that keep the PDF compile inside this module (#281): what privacy cannot hold.
#[cfg(test)]
mod pdf_guard_tests;

#[cfg(test)]
mod discarded_tests;

// The enforcement of "the review timer and the per-row reviewed record are INTERNAL ONLY".
#[cfg(test)]
mod internal_only_tests;

#[cfg(test)]
mod operator_only_tests;

#[cfg(test)]
mod operator_path_tests;

// A dependency audit that did not run names its repository in every client file (#591).
#[cfg(test)]
mod dep_note_repo_tests;

// The other osv-scanner notes name their repository in a package of several (#893).
#[cfg(test)]
mod other_osv_note_repo_tests;
// The private-copy note names its repository in a package of several (#992).
#[cfg(test)]
mod private_copy_note_repo_tests;
// A check that did not finish on a file: its rule is nowhere clean, and the package can be released.
#[cfg(test)]
mod unfinished_check_tests;
// What Semgrep leaves out by itself: found now, or named, and no rule of it is clean.
#[cfg(test)]
mod semgrep_skips_tests;

#[cfg(test)]
mod published_example_tests;

/// The cover's report version and dates held to the manifest's (#720). Fails closed: a manifest
/// that is missing or cannot be read is a refusal, never a skipped check.
pub(crate) fn cover_version_problems(
    data_json: &str,
    manifest: Option<&Vec<u8>>,
) -> Vec<report::Problem> {
    let manifest = manifest
        .and_then(|m| reading::json_of(m).ok())
        .unwrap_or_default();
    version_date_problems(data_json, &manifest)
}

#[cfg(test)]
mod cli_stage_tests;
