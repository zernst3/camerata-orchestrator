//! #742, the fitted and made-up rule id minors split from #614 (from the PR 708 reviews).
//!
//! * An id with no decision at all holds the run, as an id recorded not judged does.
//! * The All source rows and Ruled out sheets name a fitted row by its library rule.
//! * A made-up id that survives only as an absorbed place is seen by rule fit, and a Fix lists
//!   the rule it counts under, never the made-up name beside it.
//! * A fitted place lives in its library rule's area, so the scorecard counts the rule in one
//!   area row.
//! * A library row whose category a reviewer edited still counts its rule as found in the rule's
//!   own area.
//! * The uncited hold reads the rule a fitted row counts under.
//!
//! Synthetic rows only, in acme-* repositories.

use std::collections::HashMap;

use camerata_api_types::areas::Area;

use super::archive::xlsx_sheet_grid;
use super::rule_fit_tests::{decision, row, FIT_REASON};
use super::tests::{client_options, scan_report};
use crate::onboard::{Finding, MergedLocation, ScanReport};
use crate::report_export::{apply_overlay, build_report_json, category_for, AuditReportJson};
use crate::rule_fit::{FitOutcome, RuleFitBlock, HOLD_REASON_WORDS};
use crate::xlsx_export::vocabulary as v;

const RULE: &str = "ARCH-UNBOUNDED-QUERY-1";
const MADE_UP: &str = "AI-PAGINATION-ABSENT";

fn corpus_of(rules: &[(&str, &str)]) -> camerata_rules::RuleSet {
    let mut corpus = camerata_rules::RuleSet::default();
    for (id, domain) in rules {
        corpus.push(camerata_rules::bare_rule(id, domain));
    }
    corpus
}

/// `report` with `MADE_UP` fitted to `RULE`, as the rule fit stage leaves it.
fn fitted(mut report: ScanReport) -> ScanReport {
    report.assign_site_keys();
    let mut block = RuleFitBlock::default();
    block.set(decision(MADE_UP, FitOutcome::Fit, RULE, FIT_REASON));
    crate::rule_fit::finish(&mut report, block, None);
    report
}

fn column(grid: &[Vec<String>], header: &str) -> usize {
    grid[0]
        .iter()
        .position(|h| h == header)
        .unwrap_or_else(|| panic!("no {header:?} column in {:?}", grid[0]))
}

/// The rows of `sheet` whose Line cell is `line`.
fn rows_at<'a>(grid: &'a [Vec<String>], line: &str) -> Vec<&'a Vec<String>> {
    let at = column(grid, v::H_LINE);
    grid.iter().skip(1).filter(|r| r[at] == line).collect()
}

// ── Item: an id with no decision at all ───────────────────────────────────────────────────

/// #742: an id with no decision at all (an inspection stored in the app before rule fit or a run
/// with no rule library) is not judged, and holds the run like an id recorded not judged.
#[test]
fn an_id_with_no_decision_at_all_holds_the_run() {
    let mut report = scan_report();
    report.findings.push(row(
        "AI-RETRY-STORM",
        "src/retry.rs",
        44,
        "Retries have no backoff",
    ));
    report.assign_site_keys();
    assert!(
        report.ledger.rule_fit().is_empty(),
        "anti-vacuity: no decision at all"
    );
    assert_eq!(
        crate::rule_fit::not_judged_ids(&report),
        vec!["AI-RETRY-STORM".to_string()]
    );
    assert!(
        report
            .incomplete_reasons()
            .iter()
            .any(|r| r.contains(HOLD_REASON_WORDS)),
        "{:?}",
        report.incomplete_reasons()
    );

    // Beside a settled id, the one with no decision is still not judged.
    let mut report = fitted({
        let mut r = report.clone();
        r.findings.push(row(
            MADE_UP,
            "src/list.rs",
            40,
            "The orders query has no limit",
        ));
        r
    });
    assert_eq!(
        crate::rule_fit::not_judged_ids(&report),
        vec!["AI-RETRY-STORM".to_string()]
    );
    // Once it has a decision, nothing holds the run.
    let mut block = report.ledger.rule_fit().clone();
    block.set(decision("AI-RETRY-STORM", FitOutcome::NoFit, "", "no rule"));
    report.ledger.record_rule_fit(block);
    assert!(crate::rule_fit::not_judged_ids(&report).is_empty());
}

// ── Item: All source rows and Ruled out ───────────────────────────────────────────────────

/// #742: the All source rows sheet names a fitted row, and a place absorbed under its made-up
/// name, by the library rule, with the made-up name as detail in the Rule ids cell, as All
/// problems does.
#[test]
fn all_source_rows_names_a_fitted_row_by_its_library_rule() {
    let corpus = corpus_of(&[(RULE, "api-layer")]);
    let mut report = scan_report();
    let mut own = row(MADE_UP, "src/list.rs", 40, "The orders query has no limit");
    // Line 17: the base report's own row is at line 12.
    own.also_locations = vec![MergedLocation::site(
        "acme/portal",
        "src/other.rs",
        17,
        MADE_UP,
        "call_at_17()",
        false,
    )];
    report.findings.push(own);
    let report = fitted(report);
    let reviewed = apply_overlay(&report.seal(), &[], &[], &[]);
    let xlsx = crate::xlsx_export::build_workbook(&reviewed, Some(&corpus), &client_options())
        .expect("workbook");
    let problems = xlsx_sheet_grid(&xlsx, v::ALL_PROBLEMS).unwrap();
    let listed = rows_at(&problems, "40");
    let want_rules = &listed[0][column(&problems, v::H_RULES)];
    assert!(want_rules.contains("Test-fixture rule"), "{want_rules}");
    let want_ids = v::fitted_rule_ids(RULE, MADE_UP);

    // The sheet opens with a banner: its table starts at the header row.
    let sources: Vec<Vec<String>> = xlsx_sheet_grid(&xlsx, v::ALL_SOURCE_ROWS)
        .unwrap()
        .into_iter()
        .skip_while(|r| !r.iter().any(|c| c == v::H_LINE))
        .collect();
    for line in ["40", "17"] {
        let at = rows_at(&sources, line);
        assert_eq!(at.len(), 1, "one source row at line {line}: {sources:?}");
        assert_eq!(
            &at[0][column(&sources, v::H_RULES)],
            want_rules,
            "line {line}"
        );
        assert_eq!(
            at[0][column(&sources, v::H_RULE_IDS)],
            want_ids,
            "line {line}"
        );
    }
}

/// #742: the Ruled out sheet names a fitted row by its library rule in both rule cells.
#[test]
fn the_ruled_out_sheet_names_a_fitted_row_by_its_library_rule() {
    let corpus = corpus_of(&[(RULE, "api-layer")]);
    let mut report = scan_report();
    report.findings.push(row(
        MADE_UP,
        "src/list.rs",
        40,
        "The orders query has no limit",
    ));
    let sealed = fitted(report).seal();
    let mut dispositions = HashMap::new();
    let f = sealed.findings.iter().find(|f| f.line == 40).unwrap();
    dispositions.insert(
        crate::report_export::finding_key(f),
        crate::report_export::DispositionWire {
            state: "FalsePositive".to_string(),
            reason: "the query is bounded upstream".to_string(),
            ..Default::default()
        },
    );
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &dispositions);
    let xlsx = crate::xlsx_export::build_workbook(&reviewed, Some(&corpus), &client_options())
        .expect("workbook");
    let ruled_out = xlsx_sheet_grid(&xlsx, v::RULED_OUT).unwrap();
    let at = rows_at(&ruled_out, "40");
    assert_eq!(at.len(), 1, "the fitted row is ruled out: {ruled_out:?}");
    assert_eq!(
        at[0][column(&ruled_out, v::H_RULE)],
        format!("Test-fixture rule {RULE}")
    );
    assert_eq!(
        at[0][column(&ruled_out, v::H_RULE_ID)],
        v::fitted_rule_ids(RULE, MADE_UP)
    );
}

// ── Item: a made-up id that survives only as an absorbed place ────────────────────────────

/// The library rule's own row at line 61 with a place absorbed under `absorbed` at line 12.
fn library_row_absorbing(absorbed: &str) -> Finding {
    let mut own = row(RULE, "src/list.rs", 61, "The list query returns every row");
    own.also_locations = vec![MergedLocation::site(
        "acme/portal",
        "src/other.rs",
        12,
        absorbed,
        "call_at_12()",
        false,
    )];
    own
}

/// #742: a made-up id that survives only as a place absorbed into another row is seen by rule
/// fit: it is one of the run's made-up ids, and with no decision it holds the run.
#[test]
fn rule_fit_sees_a_made_up_id_that_survives_only_as_an_absorbed_place() {
    let mut report = scan_report();
    report.findings.push(library_row_absorbing(MADE_UP));
    report.assign_site_keys();
    let ids: Vec<String> = crate::rule_fit::invented_ids(&report.findings)
        .into_iter()
        .map(|i| i.id)
        .collect();
    assert_eq!(ids, vec![MADE_UP.to_string()]);
    assert_eq!(
        crate::rule_fit::not_judged_ids(&report),
        vec![MADE_UP.to_string()]
    );
}

/// #742: a Fix lists the rule a made-up id counts under, never the made-up name beside it. The
/// made-up id is fitted to the library rule; one of its places is the made-up id's own row, the
/// other was absorbed into the library rule's own row. The Fix plan lists one rule.
#[test]
fn a_fix_never_lists_an_absorbed_made_up_id_beside_the_rule_it_was_fitted_to() {
    let mut report = scan_report();
    report.findings.push(library_row_absorbing(MADE_UP));
    report.findings.push(row(
        MADE_UP,
        "src/list.rs",
        40,
        "The orders query has no limit",
    ));
    let reviewed = apply_overlay(&fitted(report).seal(), &[], &[], &[]);
    let xlsx =
        crate::xlsx_export::build_workbook(&reviewed, None, &client_options()).expect("workbook");
    let plan = xlsx_sheet_grid(&xlsx, v::FIX_PLAN).unwrap();
    let rules_at = column(&plan, v::H_RULES);
    let fix = plan
        .iter()
        .skip(1)
        .find(|r| r[rules_at].contains(RULE) || r[rules_at].contains("Unbounded query"))
        .unwrap_or_else(|| panic!("a Fix names the library rule: {plan:?}"));
    let rules = &fix[rules_at];
    assert_eq!(rules.lines().count(), 1, "one rule: {rules}");
    assert!(!rules.to_lowercase().contains("pagination"), "{rules}");
}

// ── Item: the area of a fitted place ──────────────────────────────────────────────────────

/// The scorecard rows of `report`, sorted, as (area, critical, high, medium, low, checked,
/// clean).
fn scorecard(
    report: &ScanReport,
    corpus: &camerata_rules::RuleSet,
) -> Vec<(String, usize, usize, usize, usize, usize, usize)> {
    let reviewed = apply_overlay(&report.clone().seal(), &[], &[], &[]);
    let json: AuditReportJson = build_report_json(&reviewed, Some(corpus), &client_options());
    let mut rows: Vec<_> = json
        .scorecard
        .rows
        .iter()
        .map(|r| {
            (
                r.category.clone(),
                r.critical,
                r.high,
                r.medium,
                r.low,
                r.audited_rules,
                r.clean_rules,
            )
        })
        .collect();
    rows.sort();
    rows
}

/// #742 (and the PO question it carries): a fitted place lives in its library rule's area. A
/// fitted row whose own category is another area counts its rule as checked in ONE area row of
/// the PDF scorecard, and its problem in that area, exactly as the library rule's own row at the
/// same place does; its row on All problems is in that area.
#[test]
fn a_fitted_place_lives_in_its_library_rules_area() {
    let corpus = corpus_of(&[(RULE, "api-layer")]);
    let area = category_for(RULE, Some(&corpus));
    let mut base = scan_report();
    base.provenance.audited_rule_ids = vec![RULE.to_string()];
    let made_up_row = Finding {
        category: Some("testing-style".to_string()),
        ..row(MADE_UP, "src/list.rs", 40, "The orders query has no limit")
    };
    assert_ne!(
        crate::report_export::category_for_finding(&made_up_row, Some(&corpus)),
        area,
        "anti-vacuity: the row's own area differs from the rule's"
    );
    let with_fitted = fitted({
        let mut r = base.clone();
        r.findings.push(made_up_row);
        r
    });
    let with_own = {
        let mut r = base.clone();
        r.findings.push(row(
            RULE,
            "src/list.rs",
            40,
            "The orders query has no limit",
        ));
        r.assign_site_keys();
        r
    };
    assert_eq!(
        scorecard(&with_fitted, &corpus),
        scorecard(&with_own, &corpus)
    );

    let reviewed = apply_overlay(&with_fitted.seal(), &[], &[], &[]);
    let xlsx = crate::xlsx_export::build_workbook(&reviewed, Some(&corpus), &client_options())
        .expect("workbook");
    let problems = xlsx_sheet_grid(&xlsx, v::ALL_PROBLEMS).unwrap();
    assert_eq!(
        rows_at(&problems, "40")[0][column(&problems, v::H_AREA)],
        area
    );
}

// ── Item: a category a reviewer edited ────────────────────────────────────────────────────

/// #742 (older than #696): a library row whose category a reviewer edited is shown in the
/// edited area, and its rule is still counted as found in the rule's own area, so that area
/// never counts the rule clean while Rules checked says it found a place.
#[test]
fn a_reviewer_edited_category_never_leaves_the_rule_clean_in_its_own_area() {
    use camerata_api_types::edits::{Edit, EditField};
    let corpus = corpus_of(&[(RULE, "api-layer")]);
    let area = category_for(RULE, Some(&corpus));
    let mut report = scan_report();
    report.provenance.audited_rule_ids = vec![RULE.to_string()];
    report.findings.push(row(
        RULE,
        "src/list.rs",
        40,
        "The orders query has no limit",
    ));
    report.assign_site_keys();
    let sealed = report.seal();
    let own = sealed.findings.iter().find(|f| f.line == 40).unwrap();
    let edit = Edit {
        id: "edit-000001".to_string(),
        key: own.site_key.clone(),
        field: EditField::Category,
        old: String::new(),
        new: "testing-style".to_string(),
        reason: "the reviewer reads it as a problem of the tests".to_string(),
        by: "REVIEWER".to_string(),
        at: "2026-12-01T10:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        fingerprint_at_edit: camerata_api_types::fingerprint::fingerprint(
            &own.rule_id,
            &own.snippet,
        ),
        stale: false,
        discarded_at: None,
        reapplied_from: None,
        group: None,
        group_node: None,
    };
    let reviewed = apply_overlay(&sealed, &[], &[edit], &[]);
    let json = build_report_json(&reviewed, Some(&corpus), &client_options());
    let edited_area = Area::of_category("testing-style").expect("known").label();
    assert_ne!(edited_area, area, "anti-vacuity");
    let row_of = |name: &str| {
        json.scorecard
            .rows
            .iter()
            .find(|r| r.category == name)
            .unwrap_or_else(|| panic!("no scorecard row for {name}: {:?}", json.scorecard.rows))
    };
    assert_eq!(
        row_of(edited_area).medium,
        1,
        "the place is in the edited area"
    );
    assert_eq!(
        row_of(&area).clean_rules,
        0,
        "the rule found a place, so it is not clean in its own area"
    );
}

// ── Item: the uncited hold ────────────────────────────────────────────────────────────────

/// #742: the uncited hold reads the rule a fitted row counts under. A made-up id that no class
/// grounds is uncited; once it is fitted to a library rule with a source, it is cited by that
/// rule and never held as uncited.
#[test]
fn a_fitted_row_is_cited_by_its_library_rule() {
    let mut library_rule = camerata_rules::bare_rule(RULE, "api-layer");
    library_rule.sources = vec![camerata_rules::RuleSource {
        url: "https://example.com/unbounded-queries".to_string(),
        title: "Bounded queries guide".to_string(),
        linter: None,
        relevance: None,
    }];
    let mut corpus = camerata_rules::RuleSet::default();
    corpus.push(library_rule);
    let made_up_row = row(MADE_UP, "src/list.rs", 40, "The orders query has no limit");
    assert!(
        crate::report_export::is_uncited_ai_finding(&made_up_row, Some(&corpus)),
        "anti-vacuity: no class grounds the made-up id on its own"
    );
    let report = fitted({
        let mut r = scan_report();
        r.findings.push(made_up_row);
        r
    });
    let sealed = report.seal();
    let f = sealed.findings.iter().find(|f| f.line == 40).unwrap();
    assert_eq!(crate::rule_fit::fitted_rule(f), Some(RULE), "anti-vacuity");
    assert!(!crate::report_export::is_uncited_ai_finding(
        f,
        Some(&corpus)
    ));
    let citation = crate::report_export::citation_for_finding(f, Some(&corpus));
    assert_eq!(citation.kind, "grounded", "{citation:?}");
}
