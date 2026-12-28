//! Rule fit and the client package (#616). Synthetic rows only.
//!
//! Two things are pinned here. First, the counts check still balances on a package whose rows
//! include a finding fitted to a library rule, a finding with no fit and a finding that was not
//! judged. Second, the rule candidate list is the operator's: nothing of it (its file, its name,
//! its status words, the reason recorded with a decision) is on any surface of a released
//! package, client or internal.

use std::collections::HashMap;

use super::archive::xlsx_sheet_grid;
use super::consistency::counts_problems;
use super::tests::{client_options, scan_report};
use super::*;
use crate::onboard::{Finding, ScanReport};
use crate::report_export::{build_report_json, render_data_json, ReportOptions};
use crate::rule_fit::{
    FitBy, FitOutcome, RuleCandidateList, RuleFitBlock, RuleFitDecision, CANDIDATES_FILE,
    CANDIDATES_KIND, RULE_FIT_CAPTURE, RULE_FIT_REASON_CAPTURE, STATUS_NOT_JUDGED, STATUS_NO_FIT,
};

const STEM: &str = "acme-inspection";

/// Marker words only a decision's reason holds, so a leak of one is unmistakable.
pub(super) const FIT_REASON: &str = "zqfitreason the findings are what the rule is about";
const NO_FIT_REASON: &str = "zqnofitreason no listed rule is about this";
const NOT_JUDGED_REASON: &str = "zqnotjudgedreason the judge's call had no usable answer";

pub(super) fn row(rule_id: &str, path: &str, line: usize, headline: &str) -> Finding {
    Finding {
        repo: "acme/portal".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule_id.to_string(),
        severity: "medium".to_string(),
        snippet: format!("call_at_{line}()"),
        detail: format!(
            "{headline}{}It is reachable from the public handler.",
            crate::ai_audit::HEADLINE_SEP
        ),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..Finding::default()
    }
}

pub(super) fn decision(id: &str, outcome: FitOutcome, rule: &str, reason: &str) -> RuleFitDecision {
    RuleFitDecision {
        invented_id: id.to_string(),
        outcome,
        rule_id: rule.to_string(),
        proposed: String::new(),
        reason: reason.to_string(),
        by: FitBy::Model,
        model: "claude-sonnet-5-5".to_string(),
        effort: "medium".to_string(),
    }
}

/// The clean one-row report plus three finder-named findings: one fitted, one with no fit, one
/// not judged, with their decisions recorded and applied as the stage does.
fn report_with_rule_fits() -> ScanReport {
    report_with(true)
}

/// [`report_with_rule_fits`] with every id judged: the not judged finding and its decision left
/// out, so the run is complete and a client package may be made of it.
fn judged_report_with_rule_fits() -> ScanReport {
    report_with(false)
}

fn report_with(not_judged: bool) -> ScanReport {
    let mut report = scan_report();
    report.findings.extend([
        row(
            "AI-PAGINATION-ABSENT",
            "src/list.rs",
            12,
            "The list query returns every row",
        ),
        row(
            "AI-TENANT-LEAK",
            "src/tenant.rs",
            30,
            "Tenant id is not checked",
        ),
        row(
            "AI-RETRY-STORM",
            "src/retry.rs",
            44,
            "Retries have no backoff",
        ),
    ]);
    if !not_judged {
        report.findings.retain(|f| f.rule_id != "AI-RETRY-STORM");
    }
    report.assign_site_keys();
    let mut block = RuleFitBlock::default();
    block.set(decision(
        "AI-PAGINATION-ABSENT",
        FitOutcome::Fit,
        "ARCH-UNBOUNDED-QUERY-1",
        FIT_REASON,
    ));
    block.set(decision(
        "AI-TENANT-LEAK",
        FitOutcome::NoFit,
        "",
        NO_FIT_REASON,
    ));
    if not_judged {
        block.set(decision(
            "AI-RETRY-STORM",
            FitOutcome::NotJudged,
            "",
            NOT_JUDGED_REASON,
        ));
    }
    block.calls = 1;
    block.model = "claude-sonnet-5-5".to_string();
    crate::rule_fit::finish(&mut report, block, None);
    report
}

fn package_of(report: ScanReport, options: &ReportOptions) -> ProductPackage {
    let sealed = report.seal();
    let reviewed = || crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let json = build_report_json(&reviewed(), None, options);
    let data = render_data_json(&json).expect("data.json renders");
    assemble_package(
        &reviewed(),
        None,
        options,
        STEM,
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles")
}

#[test]
fn the_fixture_has_a_fit_a_no_fit_and_a_not_judged_id() {
    let report = report_with_rule_fits();
    let fitted = report
        .findings
        .iter()
        .find(|f| f.rule_id == "AI-PAGINATION-ABSENT")
        .unwrap();
    assert_eq!(fitted.captures[RULE_FIT_CAPTURE], "ARCH-UNBOUNDED-QUERY-1");
    assert_eq!(fitted.captures[RULE_FIT_REASON_CAPTURE], FIT_REASON);
    assert_eq!(fitted.group_path[1], "rule:ARCH-UNBOUNDED-QUERY-1");
    let list = RuleCandidateList::of(&report);
    let statuses: Vec<(&str, &str)> = list
        .candidates
        .iter()
        .map(|c| (c.invented_id.as_str(), c.status.as_str()))
        .collect();
    assert_eq!(
        statuses,
        [
            ("AI-RETRY-STORM", STATUS_NOT_JUDGED),
            ("AI-TENANT-LEAK", STATUS_NO_FIT)
        ]
    );
    assert_eq!(list.fitted.len(), 1);
}

/// Done-when 4: the counts check balances, and the gate releases the package.
#[test]
fn the_counts_check_balances_on_a_package_with_fitted_and_unfitted_rows() {
    let package = package_of(judged_report_with_rule_fits(), &client_options());
    let report_json = package.report_json.clone();
    assert_eq!(
        report_json.counts.problems.total, 3,
        "anti-vacuity: every row counts"
    );
    let released = release(package).expect("the package clears the gate");
    let entries = read_zip_entries(&released.bytes).expect("the zip reads");
    let problems = counts_problems(&entries, &report_json);
    assert!(
        problems.is_empty(),
        "{}",
        problems
            .iter()
            .map(|p| format!("{} | {} | {}", p.file, p.location, p.message))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// Every operator-only term of rule fit found on any surface of a package: the file name stem,
/// the PDF's data, every member's name and text, every part and string of the workbook.
fn operator_terms_in(zip: &[u8], data_json: &str, stem: &str) -> Vec<(String, String)> {
    let terms = [
        CANDIDATES_FILE,
        CANDIDATES_KIND,
        "rule candidate",
        "rule_candidate",
        "rule-candidate",
        STATUS_NOT_JUDGED,
        RULE_FIT_CAPTURE,
        "rule fit",
        "zqfitreason",
        "zqnofitreason",
        "zqnotjudgedreason",
        "finder-named",
    ];
    let mut found: Vec<(String, String)> = Vec::new();
    let mut scan = |artifact: String, text: &str| {
        let lower = text.to_lowercase();
        for term in terms {
            if lower.contains(&term.to_lowercase()) {
                found.push((artifact.clone(), term.to_string()));
            }
        }
    };
    scan("zip file name stem".to_string(), stem);
    scan("PDF data (data.json)".to_string(), data_json);
    let entries = read_zip_entries(zip).expect("the released package is a zip");
    for (name, bytes) in &entries {
        scan(format!("member name {name}"), name);
        if name.ends_with(".xlsx") {
            for (part, part_bytes) in &read_zip_entries(bytes).expect("the workbook is a zip") {
                scan(
                    format!("{name} > {part}"),
                    &String::from_utf8_lossy(part_bytes),
                );
            }
            for cell in xlsx_strings(bytes).expect("the workbook reads") {
                scan(format!("{name} (cell text)"), &cell);
            }
        } else {
            scan(name.clone(), &String::from_utf8_lossy(bytes));
        }
    }
    found
}

/// Done-when 5: the rule candidate list is absent from the client package (the PDF's data, the
/// workbook and the JSON export), and from the operator's internal package too.
#[test]
fn nothing_of_the_rule_candidate_list_is_in_a_released_package() {
    for (what, internal) in [("client", false), ("internal", true)] {
        let options = ReportOptions {
            internal,
            ..client_options()
        };
        // A client package is made only of a run with every id judged (round 2 of #616); the
        // internal one carries the not judged id too, and is marked incomplete for it.
        let report = if internal {
            report_with_rule_fits()
        } else {
            judged_report_with_rule_fits()
        };
        let package = package_of(report, &options);
        let data_json = package.data_json.clone();
        let stem = package.stem.clone();
        let released = if internal {
            release_internal(package)
        } else {
            release(package)
        }
        .unwrap_or_else(|e| panic!("{what}: the package clears the gate: {e}"));
        let found = operator_terms_in(&released.bytes, &data_json, &stem);
        assert!(
            found.is_empty(),
            "{what}: operator-only text leaked: {found:?}"
        );
        // Anti-vacuity: the scan reads the surfaces (the finding's own headline is in them).
        let entries = read_zip_entries(&released.bytes).unwrap();
        assert!(
            entries
                .iter()
                .any(|(_, bytes)| String::from_utf8_lossy(bytes)
                    .contains("Tenant id is not checked")),
            "{what}: the unfitted finding itself is in the package"
        );
        assert!(!entries.contains_key(CANDIDATES_FILE));
    }
}

/// PO ruling on #695: when a fit lands on a rule the inspection checked, that rule is never
/// shown clean beside the finding. The Rules checked sheet says what it found and the healthy
/// list leaves it out, and the counts check still balances.
#[test]
fn a_checklist_rule_with_a_fitted_finding_never_reads_clean() {
    const RULE: &str = "ARCH-UNBOUNDED-QUERY-1";
    let build = |fitted: bool| {
        let mut report = scan_report();
        report.provenance.audited_rule_ids.push(RULE.to_string());
        // The inspection checked the repository for the rule and found nothing under it.
        report.ledger.record_rule(
            "acme/portal",
            RULE,
            crate::scan_ledger::RuleTier::Semantic,
            true,
            None,
            4,
            0,
        );
        report.ledger.record_rule(
            "acme/portal",
            "SEC-NO-RAW-SQL-CONCAT-1",
            crate::scan_ledger::RuleTier::Deterministic,
            true,
            None,
            4,
            1,
        );
        report.findings.push(row(
            "AI-PAGINATION-ABSENT",
            "src/list.rs",
            12,
            "The list query returns every row",
        ));
        report.assign_site_keys();
        if fitted {
            let mut block = RuleFitBlock::default();
            block.set(decision(
                "AI-PAGINATION-ABSENT",
                FitOutcome::Fit,
                RULE,
                FIT_REASON,
            ));
            crate::rule_fit::finish(&mut report, block, None);
        } else {
            // The judge found no library rule for it, so it stays as found (#742: an id with no
            // decision at all would hold the run).
            let mut block = RuleFitBlock::default();
            block.set(decision(
                "AI-PAGINATION-ABSENT",
                FitOutcome::NoFit,
                "",
                "no listed rule is about this",
            ));
            crate::rule_fit::finish(&mut report, block, None);
        }
        package_of(report, &client_options())
    };
    let result_of = |package: ProductPackage| -> (String, bool) {
        let healthy = package
            .report_json
            .whats_healthy
            .rules
            .iter()
            .any(|r| r.rule_id == RULE);
        let report_json = package.report_json.clone();
        let released = release(package).expect("the package clears the gate");
        let entries = read_zip_entries(&released.bytes).unwrap();
        let problems = counts_problems(&entries, &report_json);
        assert!(
            problems.is_empty(),
            "the counts balance: {}",
            problems.len()
        );
        let (_, workbook) = entries
            .iter()
            .find(|(name, _)| name.ends_with(".xlsx"))
            .expect("the workbook is in the package");
        let grid = xlsx_sheet_grid(workbook, "Rules checked").expect("the sheet reads");
        let line = grid
            .iter()
            .find(|cells| cells.iter().any(|c| c == RULE))
            .unwrap_or_else(|| panic!("the rule has a row: {grid:?}"));
        (line.join(" | "), healthy)
    };
    // Anti-vacuity: without the fit the rule reads clean and is on the healthy list.
    let (line, healthy) = result_of(build(false));
    assert!(line.contains("Clean"), "{line}");
    assert!(healthy);
    // With the fit it says what it found and is not healthy.
    let (line, healthy) = result_of(build(true));
    assert!(line.contains("Found 1 place"), "{line}");
    assert!(!line.contains("Clean"), "{line}");
    assert!(
        !healthy,
        "a rule with a finding fitted under it is not healthy"
    );
}

/// Round 2 of #616 (PO ruling 1 on #695): the release gate refuses a client package of a run with
/// a finder-named id not judged, naming the reason and the way on, while an internal package is
/// released and marked incomplete. The hold is worded without the operator's rule fit terms.
#[test]
fn a_client_package_with_an_id_not_judged_is_refused_and_an_internal_one_is_marked() {
    let report = report_with_rule_fits();
    let hold = crate::rule_fit::hold_reason(1).unwrap();
    assert!(report.incomplete_reasons().contains(&hold));
    let Err(refused) = release(package_of(report.clone(), &client_options())) else {
        panic!("a client package of a run with an id not judged is refused");
    };
    let why = refused.to_string();
    assert!(why.contains(crate::rule_fit::HOLD_REASON_WORDS), "{why}");
    assert!(why.contains("--judge-rule-fits"), "{why}");
    let internal = ReportOptions {
        internal: true,
        ..client_options()
    };
    let released = release_internal(package_of(report, &internal)).expect("internal is released");
    let entries = read_zip_entries(&released.bytes).unwrap();
    let readme = String::from_utf8_lossy(&entries[README_TXT]).to_string();
    let manifest = String::from_utf8_lossy(&entries[MANIFEST_JSON]).to_string();
    assert!(
        readme.contains(crate::INTERNAL_INCOMPLETE_README_LINE),
        "{readme}"
    );
    assert!(
        manifest.contains(crate::rule_fit::HOLD_REASON_WORDS),
        "{manifest}"
    );
}

/// #696 (PO ruling 2026-12-01, folded into #616): a fitted finding counts under its library rule
/// on every surface, from one source (#626). A Fix holding a library rule's own finding and a
/// finding fitted to that rule lists ONE rule in the Fix plan's Rules column and on its ticket,
/// its decision counts one rule, the fitted row's Rules cell names the library rule only (the
/// made-up name is detail in its Rule ids cell), and the counts and the gate's own recount count
/// one rule with problems. The row keeps its own rule id.
#[test]
fn a_fitted_finding_counts_under_its_library_rule_on_every_surface() {
    use crate::report_export::apply_overlay;
    use crate::xlsx_export::vocabulary as v;
    use camerata_api_types::decisions::{Decision, DecisionState, Scope};
    const RULE: &str = "ARCH-UNBOUNDED-QUERY-1";
    const MADE_UP: &str = "AI-PAGINATION-ABSENT";
    let base_rules = package_of(scan_report(), &client_options())
        .report_json
        .counts
        .other
        .rules_with_problems;
    let mut report = scan_report();
    report.findings.extend([
        row(RULE, "src/list.rs", 61, "The list query returns every row"),
        Finding {
            // The same area as the library rule, so the scorecard compares one area. The area
            // the row does NOT share with its rule is pinned by the scorecard test below.
            category: crate::ai_audit::categorize_rule_id(RULE),
            ..row(MADE_UP, "src/list.rs", 40, "The orders query has no limit")
        },
    ]);
    report.assign_site_keys();
    let mut block = RuleFitBlock::default();
    block.set(decision(MADE_UP, FitOutcome::Fit, RULE, FIT_REASON));
    crate::rule_fit::finish(&mut report, block, None);
    let sealed = report.seal();
    let fitted = sealed
        .findings
        .iter()
        .find(|f| f.line == 40)
        .expect("the fitted row");
    assert_eq!(fitted.rule_id, MADE_UP, "the row keeps its own rule id");
    // The reviewer confirms the library rule's own place and leaves the fitted one open.
    let own = sealed.findings.iter().find(|f| f.line == 61).unwrap();
    let confirmed = Decision {
        id: "dec-000001".to_string(),
        key: own.site_key.clone(),
        state: DecisionState::Confirmed,
        reason: "a real problem".to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "REVIEWER".to_string(),
        decided_at: "2026-12-01T10:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        engine_version: "0.0.0-test".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        ruling_scope: None,
        revoked_at: None,
    };
    let reviewed = apply_overlay(&sealed, std::slice::from_ref(&confirmed), &[], &[]);
    let options = client_options();
    let xlsx = crate::xlsx_export::build_workbook(&reviewed, None, &options).expect("workbook");
    let col = |grid: &[Vec<String>], header: &str| {
        grid[0]
            .iter()
            .position(|h| h == header)
            .unwrap_or_else(|| panic!("no {header:?} column in {:?}", grid[0]))
    };

    // The Fix plan: one Fix for the two places, one rule, and the decision counts one rule.
    let plan = xlsx_sheet_grid(&xlsx, v::FIX_PLAN).unwrap();
    let fix = plan
        .iter()
        .skip(1)
        .find(|r| r[col(&plan, v::H_RULES)].contains(RULE))
        .unwrap_or_else(|| panic!("a Fix names the library rule: {plan:?}"));
    let rules = &fix[col(&plan, v::H_RULES)];
    assert_eq!(rules.lines().count(), 1, "one rule: {rules}");
    assert!(!rules.contains(MADE_UP), "{rules}");
    assert!(!rules.to_lowercase().contains("pagination"), "{rules}");
    let state = &fix[col(&plan, v::H_DECISION_SO_FAR)];
    assert!(state.contains(v::NOT_INDIVIDUALLY_REVIEWED), "{state}");
    assert!(!state.contains(" of 2 rules"), "one rule, not two: {state}");
    assert!(
        plan.iter()
            .skip(1)
            .all(|r| !r[col(&plan, v::H_RULES)].contains(MADE_UP)),
        "no Fix lists the made-up name as a rule: {plan:?}"
    );

    // The fitted row on All problems: its Rules cell is the library rule; the made-up name is
    // detail in its Rule ids cell.
    let problems = xlsx_sheet_grid(&xlsx, v::ALL_PROBLEMS).unwrap();
    let at_40 = problems
        .iter()
        .skip(1)
        .find(|r| r[col(&problems, v::H_LINE)] == "40")
        .expect("the fitted row is listed");
    let own_at_61 = problems
        .iter()
        .skip(1)
        .find(|r| r[col(&problems, v::H_LINE)] == "61")
        .expect("the library rule's own row is listed");
    assert_eq!(
        at_40[col(&problems, v::H_RULES)],
        own_at_61[col(&problems, v::H_RULES)],
        "the same rule as the library rule's own row"
    );
    let ids = &at_40[col(&problems, v::H_RULE_IDS)];
    assert!(ids.starts_with(RULE), "{ids}");
    assert!(
        ids.contains(MADE_UP),
        "the made-up name is detail on the row: {ids}"
    );

    // The ticket closes one rule.
    let tickets = String::from_utf8(
        crate::xlsx_export::tickets::tickets_csv(&reviewed, None, &HashMap::new())
            .expect("tickets"),
    )
    .unwrap();
    assert!(tickets.contains(RULE), "{tickets}");
    assert!(!tickets.contains(MADE_UP), "{tickets}");

    // The counts and the gate's own recount: one rule with problems more than the base report.
    let json = build_report_json(&reviewed, None, &options);
    // The PDF scorecard ("N checked, M clean") reads the same rule as the workbook: the report
    // with the fitted row has the same rules checked and clean as the one with only the library
    // rule's own row, and its three things this week never print the made-up name.
    let plain = {
        let mut r = scan_report();
        r.findings.push(row(
            RULE,
            "src/list.rs",
            61,
            "The list query returns every row",
        ));
        r.assign_site_keys();
        let sealed = r.seal();
        let own = sealed.findings.iter().find(|f| f.line == 61).unwrap();
        let confirmed = Decision {
            key: own.site_key.clone(),
            ..confirmed
        };
        build_report_json(
            &apply_overlay(&sealed, &[confirmed], &[], &[]),
            None,
            &options,
        )
    };
    let totals = |j: &crate::report_export::AuditReportJson| {
        j.scorecard
            .rows
            .iter()
            .fold((0, 0), |(a, c), r| (a + r.audited_rules, c + r.clean_rules))
    };
    assert_eq!(
        totals(&json),
        totals(&plain),
        "the PDF scorecard counts the fitted row under its library rule"
    );
    for item in &json.three_things.items {
        assert!(
            !item.place.contains(MADE_UP),
            "the three things name the counted rule: {}",
            item.place
        );
    }
    let data = render_data_json(&json).expect("data.json renders");
    let package = assemble_package(
        &reviewed,
        None,
        &options,
        STEM,
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles");
    let report_json = package.report_json.clone();
    assert_eq!(
        report_json.counts.other.rules_with_problems,
        base_rules + 1,
        "the fitted finding counts under its library rule"
    );
    let released = release(package).expect("the package clears the gate");
    let entries = read_zip_entries(&released.bytes).expect("the zip reads");
    let problems = counts_problems(&entries, &report_json);
    assert!(
        problems.is_empty(),
        "{}",
        problems
            .iter()
            .map(|p| format!("{} | {} | {}", p.file, p.location, p.message))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// #616 round 3: a fitted row with a place absorbed under its own made-up name lists the made-up
/// id once, in the "filed by the finder as" detail, and never again as a rule of its own.
#[test]
fn a_fitted_row_with_an_absorbed_place_of_its_own_name_lists_the_made_up_id_once() {
    use crate::xlsx_export::vocabulary as v;
    const RULE: &str = "ARCH-UNBOUNDED-QUERY-1";
    const MADE_UP: &str = "AI-PAGINATION-ABSENT";
    let mut report = scan_report();
    let mut fitted = row(MADE_UP, "src/list.rs", 40, "The orders query has no limit");
    fitted.also_locations = vec![crate::onboard::MergedLocation::site(
        "acme/portal".to_string(),
        "src/other.rs".to_string(),
        12,
        MADE_UP.to_string(),
        "call_at_12()".to_string(),
        false,
    )];
    report.findings.push(fitted);
    report.assign_site_keys();
    let mut block = RuleFitBlock::default();
    block.set(decision(MADE_UP, FitOutcome::Fit, RULE, FIT_REASON));
    crate::rule_fit::finish(&mut report, block, None);
    let sealed = report.seal();
    let reviewed = crate::report_export::apply_overlay(&sealed, &[], &[], &[]);
    let xlsx =
        crate::xlsx_export::build_workbook(&reviewed, None, &client_options()).expect("workbook");
    let problems = xlsx_sheet_grid(&xlsx, v::ALL_PROBLEMS).unwrap();
    let col = problems[0].iter().position(|h| h == v::H_RULE_IDS).unwrap();
    let line = problems[0].iter().position(|h| h == v::H_LINE).unwrap();
    let ids = &problems
        .iter()
        .skip(1)
        .find(|r| r[line] == "40")
        .expect("the fitted row")[col];
    assert_eq!(ids.matches(MADE_UP).count(), 1, "{ids}");
    assert!(ids.starts_with(RULE), "{ids}");
}

/// #696 round 4: the PDF scorecard counts a fitted rule in the rule's OWN area, not in the area
/// of the made-up row. The fitted row is the only row of the rule, the rule is on the checklist,
/// the row's category differs from the rule's area and a real corpus is passed. The area of the
/// rule has one fewer clean rule than the same report with no rows, and the Rules checked sheet
/// says the same: the rule found the place.
#[test]
fn the_pdf_scorecard_counts_a_fitted_rule_in_the_rules_own_area() {
    use crate::report_export::{apply_overlay, category_for};
    use crate::xlsx_export::vocabulary as v;
    const RULE: &str = "ARCH-UNBOUNDED-QUERY-1";
    const MADE_UP: &str = "AI-PAGINATION-ABSENT";
    let mut corpus = camerata_rules::RuleSet::default();
    corpus.push(camerata_rules::bare_rule(RULE, "api-layer"));
    let area = category_for(RULE, Some(&corpus));
    let mut report = scan_report();
    report.provenance.audited_rule_ids = vec![RULE.to_string()];
    let none = report.clone();
    let fitted_row = Finding {
        category: Some("testing-style".to_string()),
        ..row(MADE_UP, "src/list.rs", 40, "The orders query has no limit")
    };
    assert_ne!(
        crate::report_export::category_for_finding(&fitted_row, Some(&corpus)),
        area,
        "the row's own area differs from the rule's"
    );
    report.findings.push(fitted_row);
    report.assign_site_keys();
    let mut block = RuleFitBlock::default();
    block.set(decision(MADE_UP, FitOutcome::Fit, RULE, FIT_REASON));
    crate::rule_fit::finish(&mut report, block, None);
    let options = client_options();
    let clean_in_area = |r: &ScanReport| {
        let reviewed = apply_overlay(&r.clone().seal(), &[], &[], &[]);
        let json = build_report_json(&reviewed, Some(&corpus), &options);
        json.scorecard
            .rows
            .iter()
            .find(|row| row.category == area)
            .unwrap_or_else(|| panic!("no scorecard row for {area}"))
            .clean_rules
    };
    assert_eq!(clean_in_area(&none), 1, "the rule is clean with no rows");
    assert_eq!(
        clean_in_area(&report),
        0,
        "the rule found a place, so its area has one fewer clean rule"
    );
    let reviewed = apply_overlay(&report.seal(), &[], &[], &[]);
    let xlsx =
        crate::xlsx_export::build_workbook(&reviewed, Some(&corpus), &options).expect("workbook");
    let checked = xlsx_sheet_grid(&xlsx, v::RULES_CHECKED).unwrap();
    let id_col = checked[0].iter().position(|h| h == v::H_RULE_ID).unwrap();
    let result_col = checked[0].iter().position(|h| h == v::H_RESULT).unwrap();
    let result = &checked
        .iter()
        .skip(1)
        .find(|r| r[id_col] == RULE)
        .expect("the rule is on Rules checked")[result_col];
    assert!(result.starts_with("Found"), "{result}");
}

/// #696 round 4: the three things box names the counted rule for a fitted row, never the
/// made-up id. The fitted row is the only row and is critical, so it is always in the box.
#[test]
fn the_three_things_place_of_a_fitted_row_ends_with_the_counted_rule() {
    use crate::report_export::apply_overlay;
    const RULE: &str = "SEC-NO-OPEN-REDIRECT-1";
    const MADE_UP: &str = "AI-NEXT-PARAM-TARGET";
    const DETAIL: &str = "The next parameter is redirected to without validation, an open redirect";
    // Library rules never have an AI- id, so the corpus holds only the library rule. A fitted
    // row reaches the box when its class is cited: the made-up id and detail classify as an open
    // redirect, and the corpus holds that class's grounding rule with a source.
    assert_eq!(
        crate::report_export::classify_ai_finding(MADE_UP, None, DETAIL),
        Some(crate::report_export::AiFindingClass::OpenRedirect)
    );
    let mut library_rule = camerata_rules::bare_rule(RULE, "security");
    library_rule.sources = vec![camerata_rules::RuleSource {
        url: "https://example.com/open-redirect".to_string(),
        title: "Open redirect guide".to_string(),
        linter: None,
        relevance: None,
    }];
    let mut corpus = camerata_rules::RuleSet::default();
    corpus.push(library_rule);
    let mut report = scan_report();
    report.findings.push(Finding {
        severity: "critical".to_string(),
        ..row(MADE_UP, "src/list.rs", 40, DETAIL)
    });
    report.assign_site_keys();
    let mut block = RuleFitBlock::default();
    block.set(decision(MADE_UP, FitOutcome::Fit, RULE, FIT_REASON));
    crate::rule_fit::finish(&mut report, block, None);
    let sealed = report.seal();
    let fitted = sealed.findings.iter().find(|f| f.line == 40).unwrap();
    // The reviewer confirms the place, so it is a real problem to do now.
    let confirmed = camerata_api_types::decisions::Decision {
        id: "dec-000001".to_string(),
        key: fitted.site_key.clone(),
        state: camerata_api_types::decisions::DecisionState::Confirmed,
        reason: "a real problem".to_string(),
        scope: camerata_api_types::decisions::Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "REVIEWER".to_string(),
        decided_at: "2026-12-01T10:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        engine_version: "0.0.0-test".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        ruling_scope: None,
        revoked_at: None,
    };
    let reviewed = apply_overlay(&sealed, &[confirmed], &[], &[]);
    let json = build_report_json(&reviewed, Some(&corpus), &client_options());
    let item = json
        .three_things
        .items
        .iter()
        .find(|i| i.line == 40)
        .expect("the fitted row is in the box");
    assert!(item.place.ends_with(&format!("({RULE})")), "{}", item.place);
    assert!(!item.place.contains(MADE_UP), "{}", item.place);
}
