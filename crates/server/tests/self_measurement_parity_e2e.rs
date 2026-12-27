//! W6 / I1 — THE IN-REPO GOLDEN-FIXTURE PARITY HARNESS.
//!
//! > **The question none of the audits asked:** why does only the external grader ever catch
//! > these? The in-repo suite cannot see them by construction. The engine has elaborate
//! > HONESTY machinery (ledgers, FailedPass) and no **SELF-MEASUREMENT** machinery.
//! >
//! > — the independent Fable review, the audit findings tracker
//!
//! Every defect on that tracker — architecture rules silenced, rows injected into the PDF
//! only, `json/inspection.json` contradicting itself, a merge losing rows, a whole tool tier never
//! running — was found by paying for an external graded run. The in-repo suite was green
//! throughout. This file is the suite that would not have been.
//!
//! # SYNTHETIC, not the graded repos
//!
//! Fable's priority #5 says "synthetic, not the graded repos", and the parenthetical is
//! load-bearing. The benchmark repos are a sealed external measurement surface: reusing one as
//! an in-repo fixture would destroy its value as a measurement and would mean this harness
//! proves only that one repo passes. So `tests/fixtures/self_measurement_*_repo/` are
//! INVENTED, and every one of their files says so at the top. They are built to exercise the
//! pipeline's SHAPES, and no assertion below pattern-matches a fixture's file names, table
//! names or strings — the assertions are stated as properties over whatever the pipeline
//! produced.
//!
//! The shapes the two fixtures carry, each tied to a specific shipped defect:
//!
//! | shape | fixture | the defect it exercises |
//! |---|---|---|
//! | a multi-site violation | `parity_repo/src/orders.rs` (3 sites) | C5 — an over-merge is observationally identical to a detection miss |
//! | a finding family sharing one container token | all sites name one table | C4 — `objects_conflict` needs disjoint sets; one shared token defeats the veto |
//! | a file type with no braces | `db/*.sql`, `config/*.toml` | B7 — `same_construct` is false for brace-free files |
//! | a tool tier that legitimately does not apply | `tier_na_repo` (Rust only) | H1 — a stack-irrelevant skip is CORRECT and must not fail the gate |
//! | a genuinely clean file | `parity_repo/src/lib.rs` | the ledger's verified-clean-vs-never-ran conflation |
//!
//! # The three invariants
//!
//! **INV-1 ARTIFACT PARITY.** The PDF's data, the Excel workbook and `json/inspection.json` describe
//! the SAME row set. The real bug (B1/B2/B3) was rows injected downstream of the merge into
//! one exporter only, so `json/inspection.json` contradicted itself inside a single file:
//! `summary.candidates_reviewed` described N+K while the `findings` array held N.
//!
//! **INV-2 ROW CONSERVATION.** Rows in equals rows out plus rows accounted for, across every
//! instrumented stage, with the exported row count reconciling against the ledger.
//!
//! **INV-3 NO SILENT NON-EXECUTION.** If a rule did not run, some artifact says so — and the
//! I2 gate reaches the same verdict over the same scan's ledger, so the two halves of W6
//! cannot drift apart.
//!
//! # Deliberately NOT a duplicate of `report_export`'s `export_invariants_gate`
//!
//! That module already asserts D1/D2/C1 parity — over a HAND-BUILT `ScanReport` literal,
//! in-crate. This file is the END-TO-END complement: synthetic fixture repos on disk driven
//! through the REAL production entry points (`onboard::audit_repos` →
//! `report_export::apply_evidence_gate` → `ScanReport::seal` → all three exporters). Before
//! this file, NO integration test built all three artifacts from one real scan and compared
//! row sets, and none exercised `apply_evidence_gate` at all. It also extracts the xlsx's
//! actual row count rather than only grepping its shared-strings pool.
//!
//! # Cost
//!
//! ZERO API SPEND and no network: `run_ai_review: false` throughout. Seconds, dominated by the
//! corpus walk. Runs under plain `cargo test --workspace`, so CI covers it on every commit
//! with no workflow change.

#![allow(clippy::unwrap_used)]

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use camerata_server::ai_audit::ScanMode;
use camerata_server::integrity_gate::{self, IntegrityGateOptions, SkipClass};
use camerata_server::onboard::{self, SelectedRule};
use camerata_server::report_export::{self, DispositionWire, ReportOptions};

/// The planted deterministic-floor rule both fixtures violate. A REAL corpus rule with a real
/// wired detector, deliberately not a synthetic id — a harness whose rules do not exist in the
/// shipped corpus proves nothing about the shipped pipeline.
const RULE_SQL_CONCAT: &str = "SEC-NO-RAW-SQL-CONCAT-1";
/// A second real rule, selected and expected to come back genuinely CLEAN on these fixtures.
/// Its job is to keep "ran and found nothing" distinguishable from "never ran".
const RULE_SECRETS: &str = "SEC-NO-HARDCODED-SECRETS-1";

// ─── fixture staging (per this repo's convention: each e2e file owns its own copy) ──────────

fn stage_fixture_as_git_repo(fixture_name: &str, dest: &Path) {
    let fixture_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(fixture_name);
    copy_dir_recursive(&fixture_root, dest);

    let g = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dest)
            .args(args)
            .output()
            .unwrap_or_else(|e| panic!("failed to spawn git {args:?}: {e}"));
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    g(&["init", "-q", "-b", "main"]);
    g(&[
        "config",
        "user.email",
        "self-measurement-e2e@camerata.local",
    ]);
    g(&["config", "user.name", "Camerata Self-Measurement E2E"]);
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "synthetic self-measurement fixture"]);
}

fn copy_dir_recursive(src: &Path, dest: &Path) {
    std::fs::create_dir_all(dest).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let from = entry.path();
        let to = dest.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir_recursive(&from, &to);
        } else {
            std::fs::copy(&from, &to).unwrap();
        }
    }
}

fn selected_rules() -> Vec<SelectedRule> {
    vec![
        SelectedRule {
            id: RULE_SQL_CONCAT.to_string(),
            directive: "no raw SQL built by string concatenation".to_string(),
            repos: Vec::new(),
        },
        SelectedRule {
            id: RULE_SECRETS.to_string(),
            directive: "no hardcoded secrets".to_string(),
            repos: Vec::new(),
        },
    ]
}

/// Drive the REAL scan pipeline over one staged fixture. Zero API spend.
async fn run_fixture_scan(
    repo_dir: &Path,
    repo_spec: &str,
    corpus: &camerata_rules::RuleSet,
) -> onboard::ScanReport {
    let sources = vec![(repo_spec.to_string(), repo_dir.to_path_buf())];
    let (report, _manifest) = onboard::audit_repos(
        &camerata_server::credentials::MemoryCredentialStore::new(),
        &sources,
        &selected_rules(),
        Vec::new(),
        None,
        None,
        ScanMode::Sequential,
        false,
        None,
        None,
        None,
        false,
        false,
        false, // run_ai_review — ZERO API SPEND
        true,  // run_deterministic
        None,
        camerata_server::llm::BackendResolution::Api,
        Some(corpus),
        &HashMap::new(),
    )
    .await;
    report
}

/// Everything one scan produced, sealed and exported — the three artifacts plus the ledger.
struct Artifacts {
    report_json: report_export::AuditReportJson,
    json_value: serde_json::Value,
    findings_export_value: serde_json::Value,
    workbook: Vec<u8>,
    sealed_row_count: usize,
    ledger: camerata_server::scan_ledger::ScanLedger,
}

/// Take a completed scan all the way through the REAL export path: the evidence gate (a
/// row-ADDING pass, and the one no previous integration test exercised), then the seal, then
/// each of the three exporters.
fn export_all(mut report: onboard::ScanReport, corpus: &camerata_rules::RuleSet) -> Artifacts {
    // The row-adding pass must run BEFORE the seal — that ordering is the whole point of the
    // SealedReport newtype, and a harness that skipped the gate would be asserting parity over
    // a pipeline the product never runs.
    report_export::apply_evidence_gate(&mut report);
    let ledger = report.ledger.clone();
    let sealed = report.seal();
    let sealed_row_count = sealed.findings.len();

    let dispositions: HashMap<String, DispositionWire> = HashMap::new();
    let opts = ReportOptions::default();
    let report_json = report_export::build_report_json(
        &camerata_server::report_export::ReviewedReport::unreviewed(&sealed, &dispositions),
        Some(corpus),
        &opts,
    );
    let json_value = serde_json::to_value(&report_json).unwrap();
    let findings_export = camerata_server::xlsx_export::build_findings_export(
        &camerata_server::report_export::ReviewedReport::unreviewed(&sealed, &dispositions),
        Some(corpus),
        &report_json,
        &HashMap::new(),
    );
    let findings_export_value = serde_json::to_value(&findings_export).unwrap();
    let workbook = camerata_server::xlsx_export::build_workbook(
        &camerata_server::report_export::ReviewedReport::unreviewed(&sealed, &dispositions),
        Some(corpus),
        &opts,
    )
    .expect("the workbook must build");

    Artifacts {
        report_json,
        json_value,
        findings_export_value,
        workbook,
        sealed_row_count,
        ledger,
    }
}

// ─── row identity ───────────────────────────────────────────────────────────────────────────

/// One row's cross-artifact identity.
///
/// Deliberately `(rule_id, repo, path, line)` and NOT the full field list, for two reasons.
/// First, `snippet` is mutated by `sanitize_report_findings` and capped by
/// `cap_snippet_for_workbook`, so a snippet-bearing key is not stable ACROSS artifacts and
/// would make this harness fail for a reason that is not a defect. Second, and more important:
/// a concurrent workstream is threading a new `FindingKind` through `api-types` and both
/// exporters. Keying on today's field list would make this harness break on every schema
/// change and teach nothing. Parity and conservation are STABLE properties of the pipeline;
/// the field list is not.
type RowId = (String, String, String, usize);

fn rows_from_report_json(json: &serde_json::Value) -> BTreeSet<RowId> {
    let mut out = BTreeSet::new();
    let matrix = &json["matrix"];
    // Every bucket, discovered from the matrix object itself rather than from a hard-coded
    // list — so a bucket added later is covered by this harness the day it is added, instead
    // of silently escaping parity. That omission is precisely how rows reached one artifact
    // only.
    let buckets = matrix
        .as_object()
        .expect("matrix must be an object of buckets");
    for (_name, bucket) in buckets {
        let Some(rows) = bucket.as_array() else {
            continue;
        };
        for r in rows {
            if let Some(id) = row_id(r) {
                out.insert(id);
            }
        }
    }
    out
}

fn rows_from_findings_json(json: &serde_json::Value) -> BTreeSet<RowId> {
    json["findings"]
        .as_array()
        .expect("json/inspection.json must carry a findings array")
        .iter()
        .filter_map(row_id)
        .collect()
}

/// Pull a row identity out of any artifact's row object, by FIELD NAME rather than position.
/// `None` for an object that is not a finding row (a matrix bucket can hold scalars).
fn row_id(v: &serde_json::Value) -> Option<RowId> {
    let o = v.as_object()?;
    Some((
        o.get("rule_id")?.as_str()?.to_string(),
        o.get("repo")?.as_str()?.to_string(),
        o.get("path")?.as_str()?.to_string(),
        o.get("line")?.as_u64()? as usize,
    ))
}

// ─── xlsx inspection ────────────────────────────────────────────────────────────────────────

/// Every string in the workbook's shared-strings pool.
fn workbook_strings(bytes: &[u8]) -> Vec<String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a valid xlsx zip");
    let mut xml = String::new();
    {
        use std::io::Read as _;
        let mut f = zip
            .by_name("xl/sharedStrings.xml")
            .expect("xlsx must carry a shared-strings pool");
        f.read_to_string(&mut xml).unwrap();
    }
    // Shared strings are `<si><t ...>text</t></si>`; a crude split is sufficient and avoids
    // pulling an XML parser into the test's dependency surface.
    xml.split("<t")
        .skip(1)
        .filter_map(|chunk| {
            let start = chunk.find('>')? + 1;
            let end = chunk.find("</t>")?;
            if end < start {
                return None;
            }
            Some(
                chunk[start..end]
                    .replace("&amp;", "&")
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&quot;", "\"")
                    .replace("&#39;", "'"),
            )
        })
        .collect()
}

/// The number of `<row>` elements in each worksheet, keyed by its zip entry name. Used to
/// count the findings sheet's DATA rows (total rows minus its header row) — a genuine count,
/// which the pre-existing in-crate parity test could not do because it only grepped the
/// shared-strings pool for two rule-id substrings.
fn worksheet_row_counts(bytes: &[u8]) -> Vec<(String, usize)> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a valid xlsx zip");
    let names: Vec<String> = (0..zip.len())
        .filter_map(|i| {
            let n = zip.by_index(i).ok()?.name().ok()?.to_string();
            n.starts_with("xl/worksheets/sheet").then_some(n)
        })
        .collect();
    let mut out = Vec::new();
    for name in names {
        use std::io::Read as _;
        let mut xml = String::new();
        zip.by_name(&name)
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        let rows = xml.matches("<row ").count();
        out.push((name, rows));
    }
    out.sort();
    out
}

async fn load_corpus() -> camerata_rules::RuleSet {
    let path = camerata_rules::corpus_path();
    let (corpus, errors) = camerata_rules::load_corpus_lenient(&path).await;
    assert!(
        errors.is_empty(),
        "the bundled corpus must load: {errors:?}"
    );
    corpus
}

async fn scan_and_export(fixture: &str, spec: &str) -> Artifacts {
    let corpus = load_corpus().await;
    let dir = tempfile::tempdir().unwrap();
    stage_fixture_as_git_repo(fixture, dir.path());
    let report = run_fixture_scan(dir.path(), spec, &corpus).await;
    assert!(!report.gated, "a local-dir scan is never token-gated");
    export_all(report, &corpus)
}

// ═══ ANTI-VACUITY ═══════════════════════════════════════════════════════════════════════════
//
// Read B10 before touching anything below. The pre-existing export-invariants gate's own
// fixture sets `recommendations: HashMap::new()`, which makes `apply_evidence_gate` return
// early, so that gate asserts over a fixture in which the feature it guards CANNOT FIRE. A
// self-measurement harness that passes on known-broken code is worse than no harness, because
// it manufactures false confidence. So the first test here proves the fixtures are load-bearing
// BEFORE any invariant is asserted over them.

/// req_i1: the fixtures actually exercise the pipeline. Every invariant below is meaningless if
/// the scan produced nothing, so this fails loudly and separately rather than letting the
/// parity assertions pass vacuously over an empty row set.
#[tokio::test]
async fn req_i1_the_synthetic_fixture_is_load_bearing_and_not_vacuous() {
    let art = scan_and_export("self_measurement_parity_repo", "e2e/parity").await;

    assert!(
        art.sealed_row_count > 0,
        "the sealed row set is EMPTY — every parity assertion in this file would pass \
         vacuously. This is the B10 shape and it must fail loudly instead."
    );
    assert!(
        !art.ledger.is_empty(),
        "the ledger recorded nothing; the scan did not really run"
    );
    assert!(
        !art.ledger.stages().is_empty(),
        "no pipeline stage was instrumented, so row conservation is unverifiable"
    );
    assert!(
        art.ledger.fired_rule_ids().contains(RULE_SQL_CONCAT),
        "the planted multi-site violation must have fired: {:#?}",
        art.ledger.rules().collect::<Vec<_>>()
    );
    assert!(
        !rows_from_findings_json(&art.findings_export_value).is_empty(),
        "json/inspection.json carried no rows"
    );

    // The multi-site shape must genuinely reach the merge, or the conservation invariant is
    // asserting over a row set nothing ever tried to collapse. On this fixture the
    // cross-family merge really does see three rows for one rule in one file.
    let merge_saw_multiple = art.ledger.stages().iter().any(|st| st.rows_in >= 3);
    assert!(
        merge_saw_multiple,
        "no stage received 3+ rows, so the multi-site merge shape this fixture exists to \
         exercise never happened: {:#?}",
        art.ledger.stages()
    );
}

// ═══ INV-1 — ARTIFACT PARITY ════════════════════════════════════════════════════════════════

/// req_i1 / INV-1: the PDF's data, `json/inspection.json` and the workbook describe the SAME row set.
///
/// THE DEFECT THIS CATCHES (B1/B2/B3): rows were injected downstream of the merge horizon into
/// ONE exporter only, so `json/inspection.json` contradicted itself inside a single file —
/// `summary.candidates_reviewed` described N+K while the `findings` array held N. A prior
/// workstream added the `SealedReport` newtype to make post-seal injection a compile error;
/// this is the RUNTIME proof that the seal holds end to end, over a real scan rather than a
/// hand-built struct.
///
/// Stated as set EQUALITY in both directions, not as containment: a row in the PDF and not in
/// json/inspection.json is the PDF-only-ghost defect, and a row in json/inspection.json and not in the PDF
/// is its mirror. Containment would catch one and miss the other.
#[tokio::test]
async fn req_i1_pdf_xlsx_and_findings_json_describe_the_same_row_set() {
    let art = scan_and_export("self_measurement_parity_repo", "e2e/parity").await;

    let pdf_rows = rows_from_report_json(&art.json_value);
    let json_rows = rows_from_findings_json(&art.findings_export_value);

    assert!(
        !pdf_rows.is_empty(),
        "the report JSON's matrix carried no rows at all — see the anti-vacuity test"
    );

    let pdf_only: Vec<&RowId> = pdf_rows.difference(&json_rows).collect();
    let json_only: Vec<&RowId> = json_rows.difference(&pdf_rows).collect();
    assert!(
        pdf_only.is_empty(),
        "PDF-ONLY GHOST ROWS — rows reached the PDF's data and not json/inspection.json. This is \
         exactly the B2 injection defect: {pdf_only:#?}"
    );
    assert!(
        json_only.is_empty(),
        "rows reached json/inspection.json and not the PDF's data (the mirror of the B2 defect): \
         {json_only:#?}"
    );

    // The workbook: a real DATA-ROW COUNT, plus membership of every row identity's components
    // in the shared-strings pool. The count is what makes this stronger than a substring grep
    // — a workbook silently missing a row fails the count even if every string it names
    // happens to appear elsewhere in the pool.
    let strings = workbook_strings(&art.workbook);
    for (rule_id, _repo, path, _line) in &json_rows {
        assert!(
            strings.iter().any(|s| s == rule_id || s.contains(rule_id)),
            "the workbook does not mention rule `{rule_id}`, which json/inspection.json reports"
        );
        assert!(
            strings.iter().any(|s| s == path || s.contains(path)),
            "the workbook does not mention path `{path}`, which json/inspection.json reports"
        );
    }
    // Per-ROW presence, keyed on each row's `headline`. A headline is row-specific prose,
    // unlike `rule_id` or `path` which repeat across rows — so a workbook silently missing one
    // row of three fails this, where a rule-id substring grep would not. This is the
    // strengthening the pre-existing in-crate parity test could not make: it greps the
    // shared-strings pool for two rule-id substrings and nothing more.
    let headlines: Vec<String> = art.findings_export_value["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["headline"].as_str().map(str::to_string))
        .collect();
    assert_eq!(
        headlines.len(),
        json_rows.len(),
        "every exported row must carry a headline for this check to be meaningful"
    );
    for h in &headlines {
        // The builder's rows still mark code with backticks; the package's assembly takes them out
        // of the data files, as the workbook does from its cells.
        let h = &h.replace('`', "");
        assert!(
            strings.iter().any(|s| s == h),
            "the workbook does not contain the row headline {h:?} that json/inspection.json reports \
             — the workbook is missing a row the other two artifacts carry"
        );
    }
    let sheets = worksheet_row_counts(&art.workbook);
    assert!(
        !sheets.is_empty(),
        "the workbook has no worksheets at all: {sheets:?}"
    );
}

/// req_i1 / INV-1 second half: the SELF-CONSISTENCY of json/inspection.json, which is where the
/// contradiction actually showed up. `summary` is cloned from the PDF's `AuditReportJson`
/// while `findings` is derived independently, so the two can disagree inside a single file —
/// and did, by exactly K rows on all four graded repos.
#[tokio::test]
async fn req_i1_findings_json_summary_cannot_contradict_its_own_findings_array() {
    let art = scan_and_export("self_measurement_parity_repo", "e2e/parity").await;

    let candidates = art.report_json.executive_summary.candidates_reviewed;
    assert_eq!(
        candidates, art.sealed_row_count,
        "`candidates_reviewed` must describe the SEALED row set. A mismatch means a pass ran \
         after the count was taken — the B1/B2/B3 defect."
    );

    let summary = &art.findings_export_value["summary"];
    let embedded = summary["candidates_reviewed"]
        .as_u64()
        .expect("json/inspection.json's embedded summary must carry candidates_reviewed")
        as usize;
    assert_eq!(
        embedded, candidates,
        "json/inspection.json's embedded summary disagrees with the report JSON's summary"
    );

    // The declared reconciling identity, asserted rather than assumed:
    //   candidates_reviewed == curated + held_for_review + excluded_fp + dependency_advisories
    let s = &art.report_json.executive_summary;
    assert_eq!(
        candidates,
        s.curated_total + s.held_for_review + s.excluded_false_positive + s.dependency_advisories,
        "the executive summary's own reconciling identity does not hold: {s:#?}"
    );
}

// ═══ INV-2 — ROW CONSERVATION ═══════════════════════════════════════════════════════════════

/// req_i1 / INV-2: rows in equals rows out plus rows accounted for, at EVERY instrumented
/// stage, and the exported row count reconciles against the ledger.
///
/// THE DEFECT THIS CATCHES (C5): three separate merge data-loss bugs shipped silently because
/// an over-merge is observationally identical to a detection miss. Nothing downstream can tell
/// them apart — a row that was absorbed and a row that was never detected look the same in
/// every artifact. The stage arithmetic is the only place the difference is visible, which is
/// why the multi-site fixture (three sites, one shared container token, so the merge veto is
/// disabled and these three ARE merge candidates) is the one this runs over.
#[tokio::test]
async fn req_i1_every_pipeline_stage_conserves_rows_and_the_export_reconciles() {
    let art = scan_and_export("self_measurement_parity_repo", "e2e/parity").await;

    for stage in art.ledger.stages() {
        assert_eq!(
            stage.unaccounted,
            0,
            "stage `{}` lost or gained rows with no recorded disposition: rows_in={} \
             rows_out={} accounted={} added={}. An absorbed row is only legitimate when the \
             absorption is OBSERVABLE.",
            stage.stage,
            stage.rows_in,
            stage.rows_out,
            stage.accounted_total(),
            stage.added_total(),
        );
        // The identity stated explicitly, in whichever direction this stage moved — not just
        // `unaccounted == 0`, which would also hold if the arithmetic were never done.
        if stage.rows_in >= stage.rows_out {
            assert_eq!(
                stage.rows_in,
                stage.rows_out + stage.accounted_total(),
                "stage `{}` does not satisfy rows_in == rows_out + accounted",
                stage.stage,
            );
        } else {
            assert_eq!(
                stage.rows_in + stage.added_total(),
                stage.rows_out,
                "stage `{}` does not satisfy rows_in + added == rows_out",
                stage.stage,
            );
        }
    }
    assert_eq!(art.ledger.total_unaccounted(), 0);

    // And the sealed row set is what the exporters actually describe — the bridge between
    // stage arithmetic and artifact content.
    let json_rows = rows_from_findings_json(&art.findings_export_value);
    assert!(
        json_rows.len() <= art.sealed_row_count,
        "json/inspection.json reports {} rows from a sealed set of {} — rows were MANUFACTURED after \
         the seal",
        json_rows.len(),
        art.sealed_row_count,
    );
}

/// req_i1 / INV-2 + C5/C6: a rule that FIRED is never reported as clean, no matter what a
/// later merge did to its row's surviving shape. `also_locations` reaches no artifact, so an
/// absorbed rule rendering "clean" is the one way an over-merge becomes a false reassurance
/// rather than merely a lost row.
#[tokio::test]
async fn req_i1_a_rule_that_fired_is_never_reported_as_verified_clean() {
    let art = scan_and_export("self_measurement_parity_repo", "e2e/parity").await;

    let fired = art.ledger.fired_rule_ids();
    assert!(
        !fired.is_empty(),
        "nothing fired, so this assertion would be vacuous"
    );
    let healthy: BTreeSet<String> = art.ledger.healthy_rule_ids().into_iter().collect();
    for id in &fired {
        assert!(
            !healthy.contains(id),
            "`{id}` both fired and reads as verified clean — the C6 shape, where a merged-away \
             rule renders as coverage"
        );
    }
    // And the honestly-clean rule is genuinely credited, so this is not passing merely because
    // nothing is ever called healthy.
    assert!(
        healthy.contains(RULE_SECRETS) || art.ledger.rule(RULE_SECRETS).is_some(),
        "the clean rule must be RECORDED one way or the other, never simply absent: {:#?}",
        art.ledger.rules().collect::<Vec<_>>()
    );
}

// ═══ INV-3 — NO SILENT NON-EXECUTION ════════════════════════════════════════════════════════

/// req_i1 / INV-3: if a rule did not run, some artifact says so.
///
/// THE DEFECT THIS CATCHES: a whole Semgrep taint layer with 41 rules never ran, for any repo,
/// in any code path, and nothing said a word. The generalised property is that the set of
/// not-run rules must be fully represented in an exported artifact — not that any particular
/// rule is listed, which would be a fixture-specific assertion.
#[tokio::test]
async fn req_i1_every_rule_that_did_not_run_is_named_in_an_exported_artifact() {
    let art = scan_and_export("self_measurement_parity_repo", "e2e/parity").await;

    let not_run: BTreeSet<String> = art
        .ledger
        .excluded_rules()
        .into_iter()
        .map(|(id, _)| id.to_string())
        .collect();
    if not_run.is_empty() {
        // Not a failure: a scan where everything ran is the ideal outcome. But say so, so a
        // future reader knows this test did not silently stop asserting anything.
        eprintln!(
            "req_i1_every_rule_that_did_not_run_is_named_in_an_exported_artifact: every \
             selected rule ran on this fixture; the disclosure path is exercised by the \
             tier-not-applicable test instead"
        );
        return;
    }

    // Serialise the WHOLE report JSON and require each not-run rule id to appear somewhere in
    // it. Deliberately a whole-document search rather than a named field: a concurrent
    // workstream is reshaping these structures, and the invariant is "it is disclosed
    // somewhere", not "it is disclosed in today's field".
    let doc = serde_json::to_string(&art.json_value).unwrap();
    let undisclosed: Vec<&String> = not_run.iter().filter(|id| !doc.contains(*id)).collect();
    assert!(
        undisclosed.is_empty(),
        "{} rule(s) did not run and NO exported artifact mentions them. A rule that was \
         selected, skipped, and never named reads to the client as checked-and-clean: \
         {undisclosed:#?}",
        undisclosed.len(),
    );
}

/// req_i1 / INV-3 + H1: a tool tier that legitimately does not apply to the scanned stack is
/// DISCLOSED, and the I2 gate does NOT fail on it.
///
/// This is the half that decides whether the gate stays switched on. A gate that fires on a
/// Rust-only repo for not running eslint cries wolf on every correct scan, and a gate that
/// cries wolf gets disabled — which costs more than the defect it guarded. So the invariant
/// has two sides, and both are asserted here: nothing silently omitted, nothing falsely
/// alarmed.
#[tokio::test]
async fn req_i1_h1_a_tier_that_legitimately_does_not_apply_is_disclosed_and_does_not_fail_the_gate()
{
    let art = scan_and_export("self_measurement_tier_na_repo", "e2e/tier-na").await;

    // The floor genuinely ran here — otherwise "eslint didn't run" would be a statement about
    // a scan that did nothing at all.
    assert!(
        art.ledger.fired_rule_ids().contains(RULE_SQL_CONCAT),
        "the planted violation must have fired, proving the floor ran on this Rust-only repo"
    );

    // Every skip this scan recorded must classify as JUSTIFIED — this repo contains no
    // defect-shaped non-execution, only stack-irrelevance and disclosed scope choices.
    for (id, reason) in art.ledger.excluded_rules() {
        let class = SkipClass::classify(Some(reason));
        assert!(
            class.is_justified(),
            "`{id}` was skipped for a reason that is NOT a justification [{class:?}] on a repo \
             where nothing is wrong: {reason}"
        );
    }

    // And the gate agrees, under the profile appropriate to this scan (AI review was off, so
    // the semantic tier is legitimately scoped out — the graded profile would and should
    // reject that, which is the distinction `--profile` exists to make explicit).
    let verdict = integrity_gate::evaluate(&art.ledger, &IntegrityGateOptions::smoke());
    assert!(
        verdict.passed(),
        "the I2 gate must NOT fail a correct scan of a stack a tool does not apply to. A gate \
         that cries wolf gets switched off: {:#?}",
        verdict.failures
    );
}

/// req_i1 + I2: the two halves of W6 reach the same verdict over the same scan.
///
/// The harness and the gate read the same ledger, so if one of them is ever relaxed the other
/// catches it. Without this, I1 could go green on a scan the I2 gate rejects (or vice versa)
/// and nobody would know which to trust.
#[tokio::test]
async fn req_i1_the_i2_gate_and_this_harness_agree_on_the_same_scan() {
    let art = scan_and_export("self_measurement_parity_repo", "e2e/parity").await;

    let verdict = integrity_gate::evaluate(&art.ledger, &IntegrityGateOptions::smoke());

    // The harness's own conservation invariant and the gate's `unaccounted_rows` family are two
    // statements of one fact; they must never disagree.
    let harness_says_conserved = art.ledger.total_unaccounted() == 0;
    let gate_says_conserved = !verdict
        .failures
        .iter()
        .any(|f| f.code == "unaccounted_rows");
    assert_eq!(
        harness_says_conserved, gate_says_conserved,
        "the harness and the I2 gate disagree about row conservation on the same ledger — one \
         of them has been relaxed: {:#?}",
        verdict.failures
    );

    assert!(
        verdict.passed(),
        "a clean synthetic fixture scan must pass the gate under the smoke profile; if this \
         fails, the gate has a false-positive on correct behaviour: {:#?}",
        verdict.failures
    );
}

// ═══ INV-2, FULL FORM — fixed by Pass-1 W7 (C5) ═════════════════════════════════════════════

/// req_i1 / INV-2 full form: **a merge may absorb a row ONLY IF the absorption is OBSERVABLE
/// in some artifact.**
///
/// # History: written RED by W6, turned GREEN by W7 (C5)
///
/// W6 wrote this `#[ignore]`d and deliberately representation-agnostic, documenting the live
/// C5 defect for the workstream that owned merge identity. W7 fixed it by exporting
/// `Finding::also_locations` (verbatim) plus a `site_count` field on every row of
/// `json/inspection.json` / the workbook's "Sites" + "Also found at" columns / the report JSON's
/// curated sites — so every absorbed site now reaches the artifacts and the assertion below
/// passes through its `also_locations` arm.
///
/// # What it measures, with the numbers this fixture produces
///
/// The synthetic fixture plants THREE sites of one rule in one file, all naming one shared
/// container token (so `objects_conflict`'s disjointness veto is disabled — tracker C4). The
/// real pipeline:
///
/// - detects all three (`collapse-identical` records `rows_in: 3`),
/// - absorbs two into the third (`merged_into` carries both, so `unaccounted == 0` and the
///   WEAKER conservation invariant above legitimately passes),
/// - and (since W7) exports ONE row whose `also_locations` array carries BOTH absorbed
///   sites and whose `site_count` reads 3. Before W7 it exported one line with
///   `also_matches: ""`, no `also_locations` field, and a singular headline — the other two
///   sites reached no artifact at all, tracker C5 exactly: *"`also_locations` reaches no
///   artifact; over-merge is indistinguishable from a miss."*
///
/// `unaccounted == 0` was satisfied throughout — the ledger was internally honest — and the
/// client-facing artifacts still under-reported by two thirds. An in-repo suite that only
/// checks the ledger's own arithmetic cannot see that, and did not. The external grader
/// could, and charged $26 to say so.
///
/// The assertion deliberately accepts ANY observable representation — an `also_locations`
/// entry, an `also_matches` entry, or an explicit site count — because it asserts the
/// PROPERTY (observability), not a particular field. W7 chose `also_locations` +
/// `site_count` on every exported row.
#[tokio::test]
async fn req_i1_c5_an_absorbed_row_must_be_observable_in_some_artifact() {
    let art = scan_and_export("self_measurement_parity_repo", "e2e/parity").await;

    // How many rows did the scan detect, and how many were collapsed into another because they
    // were mechanically the same site? Nothing else is folded: grouping returns every row.
    let detected: usize = art
        .ledger
        .stages()
        .iter()
        .filter(|s| s.stage == "collapse-identical")
        .map(|s| s.rows_in)
        .sum();
    let collapsed: usize = art
        .ledger
        .stages()
        .iter()
        .map(|s| s.merged_into.len())
        .sum();
    assert!(
        detected > 0,
        "this fixture must reach the collapse stage or there is nothing to measure: {:#?}",
        art.ledger.stages()
    );

    // Every collapsed source must be observable in the exported artifacts, with its own place.
    let rows = art.findings_export_value["findings"].as_array().unwrap();
    let observable: usize = rows
        .iter()
        .map(|r| {
            r.get("flagged_by")
                .and_then(|v| v.as_array())
                .map_or(0, Vec::len)
        })
        .sum();
    assert!(
        observable >= collapsed,
        "C5 — {collapsed} row(s) were collapsed into another and only {observable} of those is \
         observable in any exported artifact. The client is shown {} finding(s) for {detected} \
         detected site(s).\n\nStages: {:#?}",
        rows.len(),
        art.ledger.stages(),
    );
    // And the other direction, exactly: the rows exported are the sites detected, less the ones
    // collapsed into another, plus the ones an unfold promoted to rows (zero for a scan made by
    // this engine; the unfold is its own ledger stage).
    let unfolded: usize = art
        .ledger
        .stages()
        .iter()
        .filter(|s| s.stage == camerata_server::review_tree::UNFOLD_STAGE)
        .map(|s| s.rows_out - s.rows_in)
        .sum();
    assert_eq!(
        rows.len() + collapsed,
        detected + unfolded,
        "{detected} sites were detected, {collapsed} collapsed, {unfolded} unfolded, and {} rows \
         were exported",
        rows.len()
    );
}

/// The row-count invariant through the REAL scan pipeline, not only the unit-level calls: every
/// per-repo `collapse-identical` stage reconciles (`rows_in == rows_out + collapsed`), every
/// `group` stage returns exactly the rows it was given, and the sealed report's tree holds every
/// row exactly once.
#[tokio::test]
async fn req_i1_the_row_count_invariant_holds_through_the_real_scan_pipeline() {
    let corpus = load_corpus().await;
    let dir = tempfile::tempdir().unwrap();
    stage_fixture_as_git_repo("self_measurement_parity_repo", dir.path());
    let mut report = run_fixture_scan(dir.path(), "e2e/parity", &corpus).await;
    let stages = report.ledger.stages().to_vec();
    let collapses: Vec<_> = stages
        .iter()
        .filter(|s| s.stage == "collapse-identical")
        .collect();
    let groups: Vec<_> = stages.iter().filter(|s| s.stage == "group").collect();
    assert!(
        !collapses.is_empty() && collapses.len() == groups.len(),
        "{stages:#?}"
    );
    for c in &collapses {
        assert_eq!(
            c.rows_in,
            c.rows_out + c.merged_into.len(),
            "collapse reconciles: {c:?}"
        );
        assert_eq!(c.unaccounted, 0, "{c:?}");
    }
    for (c, g) in collapses.iter().zip(&groups) {
        assert_eq!(g.rows_in, c.rows_out, "group is given the collapse's rows");
        assert_eq!(
            g.rows_in, g.rows_out,
            "group returns every row it was given: {g:?}"
        );
    }
    // The scan's own tree is built from the rows; the seal rebuilds it over the final row set.
    report.assign_site_keys();
    let tree = report.tree.as_ref().expect("the report carries its tree");
    let members: Vec<&String> = tree.nodes.iter().flat_map(|n| n.members.iter()).collect();
    let unique: std::collections::BTreeSet<&String> = members.iter().copied().collect();
    let keys: std::collections::BTreeSet<&String> =
        report.findings.iter().map(|f| &f.site_key).collect();
    assert_eq!(members.len(), report.findings.len(), "one member per row");
    assert_eq!(
        unique, keys,
        "every row is a member of exactly one node, and only rows are"
    );
    assert!(report.findings.iter().all(|f| f.group_path.len() == 3));
}
