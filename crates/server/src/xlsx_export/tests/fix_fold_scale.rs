//! The plan's Fixes on a large report: what folding them costs may not grow with their square
//! (#683). The review shell folds them after every decision.

use super::*;
use crate::review_tree::work_count;
use crate::review_view::test_support::{row, sealed};
use crate::review_view::work_meter::metered;

const FIXES: usize = 20_000;

/// The budget of one fold of 20,000 Fixes, in reference units of the work meter
/// (`review_view/work_meter.rs`). It costs about 720 units on a 4 core Linux machine.
const FOLD_BUDGET_UNITS: u64 = 1_700;

/// Fewer Fixes for the plan sheet: a search of every row for each of 20,000 takes many minutes.
const PLAN_FIXES: usize = 4_000;

/// The budget of the layout and the Fix plan sheet of 4,000 Fixes, in the same units.
const PLAN_SHEET_BUDGET_UNITS: u64 = 400;

/// The rows and Fixes the review tree may look at in one fold: a few for each Fix, whatever the
/// machine (`review_tree/work_count.rs`). It looks at eight.
const VISITS_PER_FIX: u64 = 10;

/// A sealed report of `fixes` Fixes with `places` rows each.
fn report_of(fixes: usize, places: usize) -> crate::onboard::SealedReport {
    let rows: Vec<Finding> = (0..fixes * places)
        .map(|n| {
            // Each rule group has its rows in each of two repositories, so it is two Fixes and
            // each names the other as the same change.
            let (i, place) = (n % fixes, n / fixes);
            let group = i / 2;
            let rule = format!("RULE-{:03}", group % 200);
            let path = match place {
                0 => format!("src/f{group}.rs"),
                _ => format!("src/f{group}_{place}.rs"),
            };
            let mut f = row(&rule, &path, 1 + group % 500, "medium");
            f.repo = ["acme/app", "acme/web"][i % 2].to_string();
            f.group_path = vec![
                format!("cat:cat{}", group % 10),
                format!("rule:{rule}"),
                format!("sub:{rule}/{group}"),
            ];
            f
        })
        .collect();
    sealed(rows, |report| {
        report.repos = vec!["acme/app".to_string(), "acme/web".to_string()];
        let findings = report.findings.clone();
        report
            .tree
            .as_mut()
            .expect("a tree")
            .refresh_fixes(&findings);
    })
}

#[test]
fn folding_twenty_thousand_fixes_stays_within_its_budget() {
    let sealed = report_of(FIXES, 1);
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
    let visits = || work_count::counts()[work_count::TOTAL];
    let before = visits();
    let fold = metered(|| subgroups::plan_facts(&reviewed, &rows, &deps, None));
    let visited = visits() - before;
    eprintln!(
        "{FIXES} Fixes: one fold cost {} reference units of a budget of {FOLD_BUDGET_UNITS} \
         ({:?} wall, not asserted) and {visited} visits",
        fold.units, fold.elapsed
    );
    assert_eq!(fold.value.len(), FIXES);
    assert!(fold
        .value
        .iter()
        .all(|f| f.to_do.len() == 1 && f.siblings.len() == 1));
    assert!(
        visited <= VISITS_PER_FIX * FIXES as u64,
        "one fold looked at {visited} rows and Fixes for {FIXES} Fixes"
    );
    assert!(
        fold.units <= FOLD_BUDGET_UNITS,
        "one fold cost {} reference units, over the budget of {FOLD_BUDGET_UNITS}",
        fold.units
    );
}

/// The rows of a Fix as the Fix plan found them before #1715: every row of All problems searched
/// for each Fix.
fn rows_of_fix_by_search<'a>(lay: &sheets::Layout<'a>, fix_id: &str) -> Vec<&'a FindingRow> {
    lay.problems
        .iter()
        .flat_map(|rep| lay.place_members[&rep.facts.site_id].clone())
        .filter(|r| r.facts.fix_id == fix_id)
        .collect()
}

#[test]
fn each_fix_on_the_plan_has_the_rows_a_search_of_all_problems_finds() {
    let sealed = report_of(60, 3);
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
    let fixes = subgroups::plan_facts(&reviewed, &rows, &deps, None);
    let lay = sheets::Layout::new(&rows, &fixes, &deps, false, true);
    assert_eq!(lay.plan.len(), 60);
    let ids = |rows: &[&FindingRow]| -> Vec<String> {
        rows.iter().map(|r| r.facts.site_id.clone()).collect()
    };
    for fix in &lay.plan {
        let kept = ids(&lay.rows_of_fix[&fix.id]);
        assert_eq!(kept.len(), 3, "{}", fix.id);
        assert_eq!(
            kept,
            ids(&rows_of_fix_by_search(&lay, &fix.id)),
            "{}",
            fix.id
        );
    }
}

/// The Fix plan sheet may not look through every row again for each Fix (#1715).
#[test]
fn the_plan_sheet_of_four_thousand_fixes_stays_within_its_budget() {
    let sealed = report_of(PLAN_FIXES, 1);
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
    let fixes = subgroups::plan_facts(&reviewed, &rows, &deps, None);
    let visits = || work_count::counts()[work_count::TOTAL];
    let before = visits();
    let sheet = metered(|| {
        let lay = sheets::Layout::new(&rows, &fixes, &deps, false, true);
        sheets::fix_plan_table(&lay, "")
    });
    let visited = visits() - before;
    eprintln!(
        "{PLAN_FIXES} Fixes: the plan sheet cost {} reference units of a budget of \
         {PLAN_SHEET_BUDGET_UNITS} ({:?} wall, not asserted) and {visited} visits",
        sheet.units, sheet.elapsed
    );
    assert_eq!(sheet.value.rows.len(), PLAN_FIXES);
    assert!(
        visited <= VISITS_PER_FIX * PLAN_FIXES as u64,
        "the plan sheet looked at {visited} rows and Fixes for {PLAN_FIXES} Fixes"
    );
    assert!(
        sheet.units <= PLAN_SHEET_BUDGET_UNITS,
        "the plan sheet cost {} reference units, over the budget of {PLAN_SHEET_BUDGET_UNITS}",
        sheet.units
    );
}
